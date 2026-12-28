import { download } from './tools.js';
import { promptReview } from './prompts.js';
import { isolateLtr, t } from './locale.js';
import { performancePanel } from './performance.js';
import { redirectPanel } from './redirects.js';
import { analyticsPanel, backlinkLookup, disavowEditor, inspectionBatch, landingPageCrawl } from './enrichment.js';
import { compareSites } from './history-metrics.js';
import { distributions } from './distributions.js';
import { api, statusClasses, indexabilityNames, savedSegments, el, formatDate, historyScoreNote, icon, reportHref, safeAddress, scoringModelLabel, siteArchitectureHref, table, urlDetailHref, urlDetailRoute } from './core.js';
import { createInventoryTable, inventoryKeys } from './inventory.js';

const discoveryNames = {
  entry: 'Starting URL',
  gsc: 'Search Console',
  ga4: 'GA4',
  link: 'Internal link',
  sitemap: t('Sitemap'),
  javascript: 'JavaScript link',
  import: t('URL list'),
  redirect: t('Redirect'),
  canonical: 'Canonical declaration',
};
const discoveryMeasurements = {
  measured: t('Measured'),
  'not-fetched': t('Not fetched'),
  'fetch-failed': 'Fetch failed',
  'redirect-policy-blocked': 'Redirect destination blocked by crawl policy',
  'depth-limit': 'Beyond the crawl depth limit',
  filtered: 'Excluded by crawl URL filters',
  'robots-blocked': 'Blocked by robots.txt',
  nofollow: 'Only discovered through nofollow links',
};
const canonicalStates = { self: 'Self-referencing', other: 'Points elsewhere', missing: 'Missing', unmeasured: t('Unmeasured') };
const metadataStates = { present: 'Present', missing: 'Missing', unmeasured: t('Unmeasured') };
const pageSizes = [25, 50, 100];
const pageSizeKey = 'sonjoo.inventory.page-size';

const ruleOutcomes = {
  pass: [t('Passed'), 'ok'],
  warn: [t('Warning'), 'warning'],
  fail: [t('Failed'), 'danger'],
  'not-measured': [t('Not measured'), ''],
};

const crawlFields = {
  title: t('Title'), metaDescription: t('Meta description'), h1: 'First H1', h1Count: 'H1 count',
  depth: 'Scheduling depth', linkDistance: 'Link distance', reachability: 'Reachability', internalOutlinkCount: 'Internal outlinks',
  status: t('HTTP status'),
  finalStatus: 'Final HTTP status',
  finalUrl: 'Final URL',
  canonical: 'Canonical',
  indexability: t('Indexability'),
};

const pageSize = 25;
const archivePageSize = 100;
const countFormat = new Intl.NumberFormat();
const items = (value) => Array.isArray(value) ? value : [];
const quantity = (value) => Number.isFinite(value) ? countFormat.format(value) : '—';

function heading(title, description) {
  return el('header', { class: 'report-section-heading investigation-heading' },
    el('h2', { tabindex: '-1' }, title), description && el('p', {}, description));
}

function statusPill(value, tone) {
  return el('span', { class: `pill ${tone ?? ''}` }, value);
}

function button(text, action, attrs = {}) {
  return el('button', { type: 'button', onclick: action, ...attrs }, text);
}

function address(value) {
  if (!value) return '—';
  const href = safeAddress(value);
  return href
    ? el('a', { class: 'investigation-address', href, target: '_blank', rel: 'noopener noreferrer' }, value)
    : el('span', { class: 'investigation-address' }, value);
}

function focusItem(item, block = 'nearest') {
  if (!item || !item.isConnected || item.closest('[hidden]')) return;
  item.focus({ preventScroll: true });
  item.scrollIntoView({ block, inline: 'nearest' });
}

function updateFocus(previous, next) {
  if ([document.body, previous].includes(document.activeElement)) focusItem(next);
}

function display(value) {
  if (value == null || value === '') return '—';
  if (typeof value !== 'object') return String(value);
  if (Array.isArray(value)) return value.join(', ') || '—';
  return JSON.stringify(value);
}

function signedChange(value) {
  if (!Number.isFinite(value)) return '—';
  const tone = value > 0 ? 'ok' : value < 0 ? 'danger' : '';
  const sign = value > 0 ? '+' : value < 0 ? '−' : '';
  return statusPill(sign + quantity(Math.abs(value)), tone);
}

function definitionList(values, className = '') {
  return el('dl', { class: className }, values.map(([label, value]) => el('div', {},
    el('dt', {}, label), el('dd', {}, value ?? '—'))));
}

function options(choices) {
  return choices.map(([value, name]) => el('option', { value }, name));
}

function field(label, control) {
  return el('div', { class: 'field investigation-field' }, el('label', { for: control.id }, label), control);
}

function disclosure(title, content, { id, open = false, size } = {}) {
  const lazy = typeof content === 'function';
  const body = el('div', { class: 'investigation-disclosure-body' }, lazy ? null : content);
  const details = el('details', { id, open, class: 'investigation-disclosure' },
    el('summary', {}, el('span', {}, title),
      size != null && el('span', { class: 'investigation-count' }, quantity(size)),
      icon('chevronDown', 15)), body);
  if (lazy && open) body.append(content());
  if (lazy && !open) {
    function mount() {
      if (!details.open) return;
      body.append(content());
      details.removeEventListener('toggle', mount);
    }
    details.addEventListener('toggle', mount);
  }
  return details;
}

function pagedTable(labels, values, row, label) {
  if (!values.length) return el('p', { class: 'investigation-empty muted' }, 'No entries recorded.');
  const wrap = table(labels, [], { label });
  const body = wrap.querySelector('tbody');
  const more = button('Show more', appendRows);
  let offset = 0;
  function appendRows() {
    const batch = values.slice(offset, offset + 50);
    const next = table(labels, batch.map(row)).querySelector('tbody');
    const first = next.firstElementChild;
    body.append(...next.children);
    offset += batch.length;
    more.hidden = offset >= values.length;
    if (document.activeElement === more && first) {
      first.tabIndex = -1;
      focusItem(first);
    }
    if (!more.hidden) more.textContent = `Show more (${quantity(values.length - offset)} remaining)`;
  }
  appendRows();
  return el('div', { class: 'investigation-paged-table' }, wrap, more);
}

function httpStatus(row) {
  if (row.status == null && row.finalStatus == null) return statusPill(t('Not fetched'));
  const code = row.status ?? row.finalStatus;
  const status = row.finalStatus ?? code;
  const value = status === code ? String(code) : `${code} → ${status}`;
  const tone = status >= 400 ? 'danger' : code >= 300 ? 'warning' : 'ok';
  const pill = statusPill(value, tone);
  if (status !== code) pill.title = `Initial HTTP ${code}, final HTTP ${status}`;
  return pill;
}

function indexability(row) {
  return el('span', { class: 'investigation-indexability', dataset: { kind: row.indexability ?? '' } },
    indexabilityNames[row.indexability] ?? row.indexability ?? t('Unknown'));
}

function discovery(row) {
  return items(row.sources).map((source) => discoveryNames[source] ?? source).join(', ');
}

function inventoryUrl(url) {
  return el('a', { class: 'investigation-url-link investigation-address', href: urlDetailHref(url),
    dataset: { crawlUrl: url } }, url);
}

function localEvidence(base,selection) {
  const endpoint = base + '/evidence';
  const source = el('input', { id: 'evidence-source', required: true, maxlength: 120, placeholder: 'e.g. Sales export' });
  const date = el('input', { id: 'evidence-date', type: 'date', required: true });
  const format = el('select', { id: 'evidence-format' }, options([['csv', 'CSV with URL column'], ['list', 'One URL per line']]));
  const input = el('textarea', { id: 'evidence-input', required: true, rows: 4, spellcheck: false,
    placeholder: 'url,visits\nhttps://example.com/,42' });
  const file = el('input', { id: 'evidence-file', type: 'file', accept: '.csv,.txt' });
  const fileStatus = el('small', { role: 'status', class: 'muted' });
  const batch = el('select', { id: 'evidence-batch' });
  const against = el('select', { id: 'evidence-against' });
  const outcome = el('select', { id: 'evidence-outcome' });
  const search = el('input', { id: 'evidence-search', type: 'search', placeholder: 'URL or value' });
  const message = el('p', { class: 'investigation-result-status', role: 'status' });
  const results = el('div', { class: 'investigation-stack' });
  const download = el('a', { class: 'investigation-download' }, icon('download', 16), 'Evidence CSV');
  const controls = (...children) => el('div', { class: 'evidence-controls' }, children);
  const upload = el('form', { class: 'investigation-stack' },
    el('p', { class: 'muted' }, 'Join up to 1,000 rows (1 MiB) to this saved crawl. No requests to the site or changes to scores.'),
    controls(field('Evidence source', source), field('Observation date', date), field('Format', format), field('Load local file', file)),
    fileStatus, field('Paste or review data', input), controls(button('Import evidence', null, { type: 'submit' })));
  const filters = el('form', { class: 'investigation-stack', hidden: true },
    controls(field('Current import', batch), field(t('Compare with'), against), field(t('Result'), outcome), field('Search evidence', search)),
    controls(button('Apply selection', null, { type: 'submit' }), download));
  const snapshot = el('small', { class: 'muted' });
  const other = el('details', { class: 'other-evidence' }, el('summary', {}, 'Import a CSV or URL list'), upload);
  const root = el('div', { class: 'investigation-filter-form' }, other, filters, message, snapshot, results);
  root.prepend(backlinkLookup(base+"/crawl",selection,csv=>{
    other.open=true;format.value="csv";source.value="Majestic Fresh · URL";date.value=new Date().toISOString().slice(0,10);input.value=csv;
  }));
  root.append(disclosure("Manual disavow export",disavowEditor));

  async function readFile(selected) {
    if (selected.size > 1024 * 1024) throw new Error('Choose a file up to 1 MiB.');
    try {
      return new TextDecoder('utf-8', { fatal: true }).decode(await selected.arrayBuffer());
    } catch { throw new Error('Choose a UTF-8 text file. Unzip the download first.'); }
  }

  file.onchange = async () => {
    const selected = file.files[0];
    fileStatus.textContent = '';
    if (!selected) return;
    input.value = '';
    try {
      const text = await readFile(selected);
      if (file.files[0] !== selected) return;
      input.value = text;
      format.value = /\.csv$/i.test(selected.name) ? 'csv' : 'list';
      fileStatus.textContent = 'Review the data before importing.';
    } catch (error) {
      if (file.files[0] === selected) fileStatus.textContent = error.message;
    }
  };
  function render(data, start = 0) {
    const end = Math.min(start + pageSize, data.rows.length);
    // Lead with the address and measurements, even when the page wasn't crawled.
    const columns = [...data.columns];
    columns[1] = 'Page URL';
    const order = ([result, url, http, indexability, row, inputUrl, ...metrics]) =>
      [result, url, ...metrics, http, indexability, row, inputUrl];
    const rows = data.rows.slice(start, end).map(([label, url, ...values]) =>
      order([label, url ? inventoryUrl(url) : display(values[3]), ...values.map(display)]));
    const grid = table(order(columns), rows, { label: 'Local URL observations' });
    results.replaceChildren(rows.length ? grid : el('p', {}, 'No matching evidence.'));
    if (grid.scrollWidth > grid.clientWidth) {
      results.prepend(el('small', { class: 'muted' }, 'Scroll sideways to see all columns.'));
    }
    if (data.rows.length > pageSize) results.append(controls(
      button('Previous rows', () => render(data, start - pageSize), { disabled: !start }),
      el('span', {}, [start + 1, end].join('–') + ' of ' + data.rows.length),
      button('Next rows', () => render(data, end), { disabled: end === data.rows.length })));
  }

  async function save(payload) {
    const saved = await api(endpoint, { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload) });
    return saved.batch;
  }

  async function load(savedBatch) {
    filters.inert = true;
    message.textContent = 'Loading evidence…';
    try {
      const params = new URLSearchParams();
      if (savedBatch) {
        filters.reset();
        params.set('batch', savedBatch);
      } else {
        for (const [key, control] of Object.entries({ batch, against, outcome, q: search })) {
          if (control.value) params.set(key, control.value);
        }
      }
      const data = await api(endpoint + '?' + params);
      filters.hidden = !data.batch;
      if (!data.batch) { message.textContent = 'No evidence imported yet.'; return; }
      const choices = data.imports.map((item) => [item.id, '#' + item.id + ' · ' + item.date + ' · ' + item.source]);
      batch.replaceChildren(...options(choices));
      batch.value = data.batch;
      against.replaceChildren(...options([['', t('No comparison')], ...choices]));
      against.value = data.against ?? '';
      against.options[batch.selectedIndex + 1].disabled = true;
      const counts = Object.entries(data.counts).map(([label, n]) => [label, label + ' (' + n + ')']);
      outcome.replaceChildren(...options([['', 'All results'], ...counts]));
      outcome.value = params.get('outcome') ?? '';
      const current = data.imports.find(item => item.id === data.batch);
      message.replaceChildren(el('span', {}, counts.map(([, text]) => text).join(' · ')));
      snapshot.textContent = ['Saved ' + formatDate(current.imported), data.note].filter(Boolean).join(' · ');
      params.set('batch', data.batch);
      params.set('export', 'csv');
      download.href = endpoint + '?' + params;
      download.hidden = false;
      render(data);
      if (savedBatch) message.prepend(el('strong', {}, 'Import #' + savedBatch + ' saved. '));
    } catch (error) {
      message.textContent = savedBatch ? 'Import #' + savedBatch + ' was saved, but the results could not be loaded. ' : error.message;
      if (savedBatch) {
        filters.hidden = true;
        results.replaceChildren();
        snapshot.textContent = '';
        message.append(button('Reload results', () => load(savedBatch)));
      }
    } finally {
      filters.inert = false;
      if (savedBatch) {
        message.tabIndex = -1;
        message.focus({ preventScroll: true });
        message.scrollIntoView({ block: 'center' });
      }
    }
  }
  filters.oninput = () => { results.replaceChildren(); snapshot.textContent = ''; download.hidden = true; message.textContent = 'Apply selection to update the results.'; };
  batch.onchange = () => {
    if (against.value === batch.value) against.value = '';
    for (const option of against.options) option.disabled = option.value === batch.value;
    outcome.value = '';
  };
  against.onchange = () => { outcome.value = ''; };
  upload.onsubmit = async (event) => {
    event.preventDefault();
    upload.inert = true;
    fileStatus.textContent = '';
    message.textContent = 'Matching URLs…';
    try {
      const saved = await save({ source: source.value, date: date.value, format: format.value, input: input.value });
      upload.reset();
      await load(saved);
    } catch (error) { message.textContent = error.message; }
    finally { upload.inert = false; }
  };
  filters.onsubmit = (event) => { event.preventDefault(); load(); };
  load();
  return root;
}

function socialMetadata(context, selection, remember) {
  const endpoint = context.base + '/crawl';
  const captures = context.result.coverage?.privateCaptures && context.base.startsWith('/api/audits/') && context.base + '/captures';
  const platform = el('select', { id: 'social-platform' }, options([
    ['', t('Both platforms')], ['og', 'Open Graph'], ['twitter', 'X / Twitter'],
  ]));
  const problem = el('select', { id: 'social-problem' }, options([
    ['', t('All tags')], ['missing', t('Missing or empty')], ['conflict', t('Conflicting values')],
    ['duplicate', t('Repeated tags')], ['fallback', t('Fallback to Open Graph')],
    ['relative', t('Relative URLs')], ['invalid', t('Invalid tags or URLs')], ['unmeasured', t('Not measured')],
  ]));
  const status = el('p', { role: 'status', class: 'muted' });
  const results = el('div', { class: 'social-results' });
  const root = disclosure(t('Social meta tags'), el('div', { class: 'investigation-stack' },
    el('div', { class: 'investigation-filter-fields' }, field(t('Platform'), platform), field(t('Tag status'), problem)),
    el('p', { class: 'muted' }, t('Recorded page tags only. X can use Open Graph when a tag is absent. Previews only use images saved in this crawl.')),
    status, results), { id: 'social-tags' });
  let active;
  const limit = 25;
  async function load(offset = 0) {
    active?.abort();
    if (!root.open) return;
    const request = new AbortController();
    active = request;
    const query = new URLSearchParams(selection());
    query.set('view', 'social');
    if (platform.value) query.set('platform', platform.value);
    if (problem.value) query.set('problem', problem.value);
    status.textContent = t('Reading recorded tags…');
    results.replaceChildren();
    try {
      const data = await api(endpoint + '?' + query + '&limit=' + limit + '&offset=' + offset, { signal: request.signal });
      if (active !== request) return;
      const end = offset + data.rows.length;
      status.textContent = data.total ? t('Showing {range} of {total} matching URLs', { range: isolateLtr(`${offset + 1}–${end}`), total: quantity(data.total) }) :
        t('No URLs match these filters. Try another tag status or platform.');
      if (!data.total) return;
      query.set('export', 'csv');
      const rows = data.rows.map(([url, ...values]) => {
        const preview = button(t('Preview & edit'), async () => {
          preview.disabled = true;
          try {
            const [{ socialPreview }, detail] = await Promise.all([
              import('./social.js'),
              api(endpoint + '?' + new URLSearchParams({ view: 'detail', url, limit: 1 }), { signal: request.signal }),
            ]);
            if (preview.isConnected && root.open && !request.signal.aborted) {
              preview.disabled = false;
              preview.focus({ preventScroll: true });
              socialPreview(results, detail, platform.value, captures);
            }
          } catch (error) {
            if (!request.signal.aborted) status.textContent = error.message;
          } finally {
            preview.disabled = false;
          }
        }, { 'aria-haspopup': 'dialog' });
        return [el('div', { class: 'stack' }, inventoryUrl(url), preview), ...values.map(value => el('bdi', {}, value))];
      });
      results.append(table(data.columns.map(name => t(name)), rows, { label: t('Social meta tags') }),
        el('div', { class: 'investigation-filter-actions' },
          button(t('Previous URLs'), () => load(offset - limit), { disabled: !offset }),
          button(t('Next URLs'), () => load(end), { disabled: end >= data.total }),
          el('a', { class: 'investigation-download', href: endpoint + '?' + query }, t('Download all matching tags CSV'))));
    } catch (error) {
      if (active === request && !request.signal.aborted) status.textContent = error.message;
    }
  }
  function onChange() {
    remember();
    load();
  }
  root.addEventListener('toggle', onChange);
  platform.onchange = problem.onchange = onChange;
  return {
    root, refresh: () => load(),
    state: () => ({ open: root.open, platform: platform.value, problem: problem.value }),
    restore(saved) {
      platform.value = saved.platform;
      problem.value = saved.problem;
      root.open = saved.open;
    },
  };
}

function siteDictionary(address, invalidate) {
  const site = safeAddress(address);
  const host = site ? new URL(site).hostname : '';
  const key = 'sonjoo.editorial.' + host;
  const languages = [['en', 'English'], ['fa', 'Persian'], ['pt', 'Portuguese'], ['ar', 'Arabic'],
    ['es', 'Spanish'], ['tr', 'Turkish'], ['ru', 'Russian']];
  const language = el('select', { id: 'dictionary-language' }, options(languages));
  const terms = el('textarea', { id: 'dictionary-words', dir: 'auto', rows: 3, spellcheck: 'false' });
  const message = el('small', { role: 'status' });
  const read = () => {
    const saved = JSON.parse(localStorage.getItem(key) || '{}');
    return Object.fromEntries(languages.map(([lang]) => [lang, saved[lang]])
      .filter(([, list]) => Array.isArray(list) && list.every(word => typeof word === 'string')));
  };
  let words = {};
  try { words = read(); }
  catch { message.textContent = 'Cannot load this browser’s dictionary.'; }
  const load = () => { terms.value = (words[language.value] || []).join('\n'); };
  language.onchange = () => { load(); message.textContent = ''; };
  load();
  const save = remove => {
    const list = remove ? [] : [...new Set(terms.value.split(/[,\s]+/u).filter(Boolean))];
    if (list.length > 200 || list.some(term => !/^[\p{L}\p{M}\p{N}\u200c]{1,64}$/u.test(term))) {
      message.textContent = 'Use up to 200 individual words, each up to 64 characters.';
      return;
    }
    try {
      const next = read();
      if (list.length) next[language.value] = list;
      else {
        if (next[language.value]?.length && !confirm(t('Remove the {language} dictionary for {host}?', {
          language: language.selectedOptions[0].text, host: isolateLtr(host),
        }))) { load(); return; }
        delete next[language.value];
      }
      const json = JSON.stringify(next);
      if (new Blob([json]).size > 32768) { message.textContent = 'Limit site dictionaries to 32 KiB.'; return; }
      if (Object.keys(next).length) localStorage.setItem(key, json);
      else localStorage.removeItem(key);
      words = next;
      load();
      invalidate();
      message.textContent = list.length ? 'Saved words · ' + list.length : 'Dictionary removed for this language.';
    } catch { message.textContent = 'Cannot save in this browser.'; }
  };
  const file = el('input', { type: 'file', accept: '.txt,text/plain', id: 'dictionary-import' });
  file.onchange = async () => {
    const selected = file.files[0];
    if (!selected) return;
    file.value = '';
    if (selected.size > 32768) { message.textContent = 'Choose a text file up to 32 KiB.'; return; }
    const lang = language.value;
    try {
      const imported = await selected.text();
      if (language.value === lang) {
        terms.value = imported;
        message.textContent = 'Check the words, then save to replace this language’s list.';
      }
    } catch { message.textContent = 'Cannot read this text file.'; }
  };
  const panel = host && disclosure('Site dictionary · ' + host, el('div', { class: 'stack' },
    el('small', {}, 'Saved in this browser for this host and language. Enter one word per line.'),
    el('div', { class: 'investigation-filter-fields' }, field('Dictionary language', language), field('Import text file', file)),
    field('Accepted words', terms),
    el('div', { class: 'row' }, button('Save words', () => save(false)),
      button('Export words', () => download(host + '-' + language.value + '.txt', terms.value)),
      button('Remove dictionary', () => save(true))), message));
  return { host, get words() { return words; }, panel };
}

function selectionEvidence(endpoint, selection, address) {
  const view = el('select', { id: 'selection-view' }, options([
    ['anchors', 'Anchor totals'], ['links', 'Link occurrences'], ['link-ideas', t('Internal link suggestions')], ['findings', 'Findings by rule'], ['phrases', 'Phrase frequencies'], ['editorial', t('Spelling and grammar')], ['semantic', t('Semantic similarity')],
  ]));
  const source = el('select', { id: 'phrase-source' }, options([
    ['body', t('Visible body sample')], ['title', t('Title')], ['headings', t('Headings')], ['anchors', 'Internal link anchors'],
  ]));
  const size = el('select', { id: 'phrase-length' }, options(['1','2','3','4','5'].map(n => [n,n])));
  size.value = '2';
  const section = el('select', { id: 'editorial-source' }, options([['body', t('Visible body sample')], ['headings', t('Headings')]]));
  const terms = el('input', { id: 'editorial-terms', maxlength: 512, placeholder: t('Words separated by commas'), dir: 'auto', spellcheck: 'false' });
  const dictionary = siteDictionary(address, () => editorial.oninput());
  const ignored = new Set();
  const rules = ['Spelling', 'Agreement', 'Repeated word'].map(value => el('input', { type: 'checkbox', value }));
  const restore = button('Restore ignored suggestions', () => { ignored.clear(); load(); }, { hidden: true });
  const editorial = el('form', { class: 'investigation-stack' },
    el('div', { class: 'investigation-filter-fields' }, field(t('Review text'), section), field(t('Ignore words (optional)'), terms),
      el('button', { type: 'submit' }, t('Review selection'))),
    el('div', { class: 'row' }, 'Skip checks', rules.map(rule => el('label', {}, rule, ' ', rule.value)), restore),
    el('small', { class: 'muted' }, 'Local suggestions for English, Persian, Portuguese, Arabic, Spanish, Turkish and Russian. Only the declared language is checked. No score changes.'),
    dictionary.panel);
  const reference = el('input', { type: 'url', placeholder: 'Optional selected URL', id: 'topic-url' });
  const threshold = el('input', { type: 'number', min: 0, max: 1, step: 0.01, value: '0.7', required: true, id: 'topic-threshold' });
  const method = el('select', { id: 'topic-method' }, options([
    ['word', t('Word vectors')], ['sentence', 'Sentence embeddings · MiniLM'],
  ]));
  const analyze = el('button', { type: 'submit' }, t('Analyze selection'));
  const includeQueries = el('input', { type: 'checkbox' });
  const suggest = el('button', { type: 'submit' }, t('Find link suggestions'));
  const cancel = trigger => button(t('Cancel analysis'), event => {
    active?.abort();
    active = undefined;
    status.textContent = t('Analysis cancelled.');
    trigger.disabled = false;
    trigger.focus();
    event.currentTarget.hidden = true;
  }, { hidden: true });
  const cancelIdeas = cancel(suggest);
  const ideas = el('form', { class: 'investigation-filter-actions' },
    el('label', {}, includeQueries, ' ', t('Include saved Search Console queries')), suggest, cancelIdeas);
  const stop = cancel(analyze);
  const semantic = el('form', { class: 'investigation-stack' },
    el('div', { class: 'investigation-filter-fields' }, field(t('Local model'), method), field(t('Compare with'), reference), field('Cosine threshold', threshold),
      el('div', { class: 'investigation-filter-actions' }, analyze, stop)));
  const phrases = el('div', { class: 'investigation-filter-fields' }, field('Text source', source), field('Words per phrase', size));
  const search = el('input', { type: 'search', id: 'selection-search', maxlength: 200 });
  const quality = el('select', { id: 'selection-quality' }, options([
    ['', 'Any assessment'], ['empty', 'Empty'], ['generic', 'Generic'], ['other', 'Other'], ['unassessed', 'Unassessed'],
  ]));
  const kind = el('select', { id: 'selection-type' }, options([['', 'All links'], ['follow', 'Follow'], ['nofollow', 'Nofollow']]));
  const controls = el('form', { class: 'investigation-filter-fields' },
    field('Anchor or URL contains', search), field('Assessment', quality), field('Link type', kind),
    el('button', { type: 'submit' }, 'Filter links'));
  const status = el('p', { role: 'status', class: 'muted' });
  const results = el('div');
  const root = disclosure(t('Content, links and segment findings'), el('div', { class: 'investigation-stack' },
    field(t('Evidence for selected URLs'), view), controls, phrases, editorial, semantic, ideas, status, results), { id: 'selection-evidence' });
  let active;
  let topic;
  let space;
  const limit = 25;
  async function load(offset = 0, run = true) {
    active?.abort();
    stop.hidden = true;
    analyze.disabled = false;
    if (!root.open) return;
    const request = new AbortController();
    active = request;
    const query = new URLSearchParams(selection());
    query.set('view', view.value);
    phrases.hidden = view.value !== 'phrases';
    if (!phrases.hidden) {
      query.set('textSource', source.value);
      query.set('n', size.value);
    }
    editorial.hidden = view.value !== 'editorial';
    if (!editorial.hidden) {
      query.set('textSource', section.value);
      restore.hidden = !ignored.size;
    }
    semantic.hidden = view.value !== 'semantic';
    if (!semantic.hidden) {
      query.set('embedding', method.value);
      query.set('threshold', threshold.value);
      if (reference.value) query.set('reference', reference.value);
      if (!run) {
        topic = undefined;
        space = undefined;
      }
      if (space) query.set('space', space);
      if (topic) query.set('topic',topic);
    }
    ideas.hidden = view.value !== 'link-ideas';
    cancelIdeas.hidden = true;
    suggest.disabled = false;
    controls.hidden = !ideas.hidden || !editorial.hidden || !semantic.hidden || !phrases.hidden || view.value === 'findings';
    if (!controls.hidden) {
      if (quality.value) query.set('quality', quality.value);
      if (kind.value) query.set('linkType', kind.value);
      if (search.value) query.set('anchorSearch', search.value);
    }
    results.replaceChildren();
    if (!editorial.hidden && !run) {
      status.textContent = 'Select Review selection to check this text.';
      return;
    }
    if (!ideas.hidden) {
      if (!run) {
        status.textContent = t('Find destination titles and keyphrases in saved text. Only selected, indexable pages are compared.');
        return;
      }
      if (includeQueries.checked) query.set('queries', '1');
      suggest.disabled = true;
      cancelIdeas.hidden = false;
    }
    if (!semantic.hidden && !run) {
      status.textContent = method.value === 'sentence'
        ? 'Analyze up to 4,096 saved body samples in English, Persian or Portuguese. Requires local MiniLM files.'
        : 'Compare saved body samples using your local word-vector index.';
      results.append(el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/features/content-links-schema/#analyze-content-in-a-segment', target: '_blank', rel: 'noreferrer' }, 'Set up local models'));
      return;
    }
    stop.hidden = semantic.hidden;
    analyze.disabled = !semantic.hidden;
    status.textContent = semantic.hidden ? 'Loading selected evidence…' : 'Analyzing saved text locally…';
    let timer;
    async function progress() {
      if (active !== request) return;
      try {
        const data = await api(endpoint + '?view=semantic&progress=1', { signal: request.signal });
        if (data && active === request && timer) {
          const label = { reading: 'Reading saved pages', embedding: 'Processing samples', grouping: 'Grouping pages' };
          status.textContent = label[data.phase] + ' · ' + quantity(data.pages);
        }
      } catch { /* The analysis request owns error reporting. */ }
      if (timer && active === request) timer = setTimeout(progress, 1200);
    }
    if (!semantic.hidden) timer = setTimeout(progress, 1200);
    try {
      if (!editorial.hidden && rules.every(rule => rule.checked)) {
        status.textContent = 'Keep at least one check active.';
        return;
      }
      const review = editorial.hidden ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ host: dictionary.host, words: dictionary.words, terms: terms.value.trim(),
          rules: rules.filter(rule => rule.checked).map(rule => rule.value), ignored: [...ignored] }) };
      const data = await api(endpoint + '?' + query + '&limit=' + limit + '&offset=' + offset, { ...review, signal: request.signal });
      if (active !== request) return;
      const c = data.coverage;
      const count = quantity(c.members) + ' of ' + quantity(c.population) + ' URLs selected. ';
      if (c.exact === false) {
        status.textContent = count + 'This aggregate report has no exact page findings.';
        return;
      }
      if (!ideas.hidden && !c.measured) {
        status.textContent = count + (c.missing
          ? t('Enable “Save text for content analysis” and crawl again to find link suggestions.')
          : t('No indexable pages in this selection.'));
        return;
      }
      status.textContent = count + (!ideas.hidden ?
        t('{measured} checked · {missing} missing text · {queries} query matches to test.', c) + ' ' +
        t('Search Console matches first, then longer phrases. Verify links on the live page.') + ' ' +
        (includeQueries.checked && !c.queryData ? t('No saved queries. Using page content only.') + ' ' : '') +
        (c.queryLimited ? t('Search Console returned a limited sample.') + ' ' : '') +
        (c.incompleteLinks ? t('Incomplete link coverage') + '. ' : '') : !editorial.hidden ?
        c.measured + ' reviewed, ' + c.unsupported + ' unsupported or unknown language, ' + c.mixedScript + ' with other scripts, ' +
        c.noWords + ' without reviewable words, ' + c.limited + ' clipped, ' + c.missing + ' missing text. ' + (c.missing ? 'Enable “Save text for content analysis” before crawling. ' : '') +
        (c.earlierCapture ? 'Earlier captures may include hidden text. ' : '') + (c.languages.length ? 'Languages · ' + c.languages.join(', ') + '. ' : '') + 'Review suggestions before applying them. ' : !semantic.hidden ?
        c.measured + ' embedded, ' + c.missing + ' missing text, ' + c.unsupported + ' unsupported or unknown language, ' + c.unmatched +
        ' without a usable vector, ' + c.limited + ' clipped at capture, ' + c.truncated + ' truncated by the model. ' +
        (c.missing ? 'Enable “Save text for content analysis” before crawling. ' : '') :
        !phrases.hidden ?
        c.measured + ' recorded, ' + c.missing + ' missing, ' + c.zero + ' with zero phrases, ' + c.limited + ' sample limits reached. ' +
        'Titles and anchors use stored excerpts. Enable text capture for body and headings. Lowercased Unicode words without stemming or language-specific segmentation. Diagnostic only. ' :
        controls.hidden ? 'Exact page failures and warnings only. ' :
        quantity(c.matched) + ' of ' + quantity(c.recorded) + ' recorded links from selected URLs. ' +
        (c.externalRecorded ? 'HTML links and recorded JavaScript links. ' : 'External link coverage unavailable. ') +
        'Text is limited to 200 characters. Generic wording is assessed on English pages. ') +
        quantity(data.total) + ' rows.';
      if (!semantic.hidden && c.clusters) {
        space = c.space;
        query.set('space', space);
        results.append(disclosure(t('Model and coverage'), el('div', {},
          el('p', {}, method.selectedOptions[0].textContent + ' (' + c.languages + '). ' + c.preprocessing + '.'),
          el('p', {}, 'Threshold ' + c.threshold + '. Focus compares each page with the selection average. Topics do not establish duplication or affect the score.'),
          el('p', { class: 'investigation-address' }, 'Vector space · ' + c.space))),
          el('div', { class: 'row' }, el('h3', {}, t('Topic clusters'), ' · ', quantity(c.clusters.length)),
            topic && el('strong', {}, 'Filtered to topic ' + topic),
            button(t('All topics'), () => { topic = undefined; load(); }, { disabled: !topic })),
          el('p', {}, 'Single-member topics are isolated at this threshold.'));
        const topics = el('div', { class: 'row' });
        const show = start => {
          const focused = topics.contains(document.activeElement);
          const end = start + 12;
          topics.replaceChildren(...c.clusters.slice(start, end).map(([id, n]) =>
            el('button', { type: 'button', 'aria-pressed': id === topic, onclick: () => { topic = id; load(); } },
              'Topic ' + id + ' · ' + n + (n === 1 ? ' isolated' : ''),
              el('meter', { min: 0, max: c.measured, value: n, 'aria-label': 'URLs in topic ' + id }))));
          if (c.clusters.length > 12) topics.append(
            button('Previous topics', () => show(start - 12), { disabled: !start }),
            button('Next topics', () => show(end), { disabled: end >= c.clusters.length }));
          if (focused) topics.firstElementChild.focus();
        };
        show(Math.floor(((topic || 1) - 1) / 12) * 12);
        results.append(topics);
      }
      if (!data.total) return;
      query.set('export', 'csv');
      const rows = data.rows.map((row) => (editorial.hidden ? row : row.slice(0, 6)).map((cell, index) => {
        if (!editorial.hidden && index === 5) {
          const key = [row[0], row[6], row[7], row[2]].join('|');
          return el('div', {}, el('bdi', { lang: row[1] }, cell),
            button('Ignore once', () => {
              if (ignored.size >= 100) { status.textContent = 'Restore ignored suggestions before skipping more than 100.'; return; }
              if (new Blob([review.body, JSON.stringify(key), ',']).size > 65536) {
                status.textContent = 'Review settings are full. Restore ignored suggestions to continue.';
                return;
              }
              ignored.add(key);
              load(offset && data.rows.length === 1 ? offset - limit : offset);
            }, { class: 'lib-small-button', 'aria-label': 'Ignore once · ' + row[3] + ' · part ' + row[6] + ', byte ' + row[7] }));
        }
        if (!ideas.hidden) return index < 2 ? inventoryUrl(cell) : el('bdi', {}, index === 4 || index >= 6 ? t(cell) : cell);
        if (!index && (!semantic.hidden || !editorial.hidden)) return inventoryUrl(cell);
        if ((!editorial.hidden && index >= 3) || (!semantic.hidden && index === 8)) return el('bdi', { lang: editorial.hidden ? row[5] : row[1] }, cell);
        return !index && !cell ? '(empty)' : cell;
      }));
      const labels = !editorial.hidden ? data.columns.slice(0, 6) : ideas.hidden ? data.columns : data.columns.map(label => t(label));
      const evidence = table(labels, rows, { label: view.selectedOptions[0].textContent });
      if (!editorial.hidden || !semantic.hidden || !ideas.hidden) {
        evidence.classList.add('content-evidence');
        for (const cell of evidence.querySelectorAll('td')) {
          cell.prepend(el('span', { class: 'evidence-label', 'aria-hidden': true }, labels[cell.cellIndex]));
        }
      }
      results.append(evidence,
        el('div', { class: 'investigation-filter-actions' },
          button(t('Previous evidence'), () => load(offset - limit), { disabled: !offset }),
          button(t('Next evidence'), () => load(offset + limit), { disabled: offset + limit >= data.total }),
          editorial.hidden ? el('a', { class: 'investigation-download', href: endpoint + '?' + query }, t('Download evidence CSV'))
          : button(t('Download evidence CSV'), async () => {
            try {
              const response = await fetch(endpoint + '?' + query, review);
              if (!response.ok) throw new Error('Review export failed.');
              download('editorial.csv', await response.text());
            } catch (error) { status.textContent = error.message; }
          })));
    } catch (error) {
      if (active === request && !request.signal.aborted) status.textContent = error.message;
    } finally {
      clearTimeout(timer);
      timer = undefined;
      if (active === request) {
        stop.hidden = cancelIdeas.hidden = true;
        suggest.disabled = analyze.disabled = false;
      }
    }
  }
  const refresh = () => { ignored.clear(); load(0, false); };
  root.addEventListener('toggle', refresh);
  source.onchange = size.onchange = view.onchange = method.onchange = refresh;
  threshold.oninput = reference.oninput = refresh;
  editorial.oninput = event => {
    if (event && dictionary.panel && dictionary.panel.contains(event.target)) return;
    ignored.clear();
    restore.hidden = true;
    active?.abort();
    active = undefined;
    results.replaceChildren();
    status.textContent = 'Select Review selection to apply these changes.';
  };
  includeQueries.onchange = refresh;
  ideas.onsubmit = editorial.onsubmit = semantic.onsubmit = controls.onsubmit = (event) => {
    event.preventDefault();
    space = topic = undefined;
    load();
  };
  return { root, refresh };
}

export function renderInventory(host, context) {
  const endpoint = context.base + '/crawl';
  const section = el('div', { class: 'investigation-crawl' });
  const roster = el('div', { id: 'crawl-list-view', class: 'investigation-stack' });
  const dimensions = el('div', { class: 'investigation-scope', hidden: true });
  const discoveryCoverage = el('div', { hidden: true });
  const select = (name, id, first, choices) => el('select', { name, id }, options([['', first], ...Object.entries(choices)]));
  const source = select('source', 'crawl-source', 'All sources', {});
  const index = select('indexability', 'crawl-indexability', t('All outcomes'), indexabilityNames);
  const status = el('input', { id: 'crawl-http-status', name: 'status', type: 'text', inputmode: 'numeric',
    pattern: '[1-5][0-9]{2}', maxlength: 3, placeholder: 'e.g. 404' });
  const textFilter = (name, id, placeholder) => el('input', { name, id, type: 'search', maxlength: 200, placeholder });
  const numberFilter = (name, id) => el('input', { name, id, type: 'number', min: 0, max: 10000, step: 1 });
  const groups = {
    'Response and indexing': [
      [t('Indexability'), index], ['HTTP status class', select('statusClass', 'crawl-status-class', 'All status classes', statusClasses)],
      [t('HTTP status'), status], ['Content type contains', textFilter('contentType', 'crawl-content-type', 'e.g. text/html')],
    ],
    'URLs and extraction': [
      ['Path contains', textFilter('path', 'crawl-path', 'e.g. /products')],
      ['URL regular expression', textFilter('urlRegex', 'crawl-url-regex', '/products/[0-9]+')],
      ['Extraction name', textFilter('extractionName', 'crawl-extraction-name', 'Color')],
      ['Exact extraction value', textFilter('extractionValue', 'crawl-extraction-value', 'Blue')],
    ],
    'Page metadata': [
      ['Canonical contains', textFilter('canonical', 'crawl-canonical', 'e.g. example.com')],
      ['Canonical state', select('canonicalState', 'crawl-canonical-state', 'Any state', canonicalStates)],
      [t('Title'), select('titleState', 'crawl-title-state', 'Any state', metadataStates)],
      [t('Meta description'), select('descriptionState', 'crawl-description-state', 'Any state', metadataStates)],
      ['H1', select('h1State', 'crawl-h1-state', 'Any state', metadataStates)],
    ],
    'Discovery and links': [
      ['Discovery source', source],
      ['Discovery measurement', select('measurement', 'crawl-measurement', 'Any outcome', {
        ...discoveryMeasurements, unmeasured: t('Unmeasured'),
      })],
      ['Max. scheduling depth', numberFilter('maxDepth', 'crawl-max-depth')],
      ['Min. inlinking pages', numberFilter('minInlinks', 'crawl-min-inlinks')],
    ],
  };
  const advanced = Object.values(groups).flat();
  const search = textFilter('q', 'crawl-search', t('URL, title, description, or H1'));
  search.setAttribute('autocomplete', 'off');
  const searchForm = el('form', { class: 'inventory-search', role: 'search', 'aria-label': t('Search inventory') },
    field(t('Search pages'), search));
  const orphan = el('input', { name: 'orphans', type: 'checkbox', value: 'true' });
  const orphanLabel = el('label', { class: 'investigation-checkbox' }, orphan, 'Orphan candidates only');
  const activeFilters = el('ul', { class: 'investigation-filter-tags', id: 'crawl-active-filters', 'aria-label': 'Active filters', hidden: true });
  const form = el('form', { class: 'investigation-filter-form', id: 'crawl-filters' },
    el('div', { class: 'inventory-filter-groups' }, Object.entries(groups).map(([name, fields]) =>
      el('fieldset', {}, el('legend', {}, name), fields.map(([label, control]) => field(label, control)),
        name === 'Discovery and links' && orphanLabel))),
    el('div', { class: 'investigation-filter-actions' },
      el('button', { type: 'reset' }, t('Clear filters')),
      el('button', { type: 'submit', class: 'primary' }, 'Apply filters')));
  const filters = el('div', { id: 'crawl-filter-panel', hidden: true }, form);
  const filterToggle = button([t('Filter URLs'), icon('chevronDown', 15)], () => {
    filters.hidden = !filters.hidden;
    filterToggle.setAttribute('aria-expanded', String(!filters.hidden));
    if (!filters.hidden) focusItem(index);
  }, { 'aria-expanded': 'false', 'aria-controls': filters.id });
  filters.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      filterToggle.click();
      focusItem(filterToggle);
    }
  });
  const membership = el('p', { id: 'crawl-membership', class: 'investigation-result-status', hidden: true });
  const notice = el('p', { id: 'crawl-notice', class: 'investigation-result-status', role: 'status' });
  const retry = button('Retry loading URLs', null, { id: 'crawl-retry', hidden: true });
  const rowsArea = el('div', { id: 'crawl-table-wrap', class: 'investigation-table' });
  const previous = button(t('Previous URLs'), () => changePage(offset - limit),
    { id: 'crawl-previous', disabled: true });
  const next = button(t('Next URLs'), () => changePage(offset + limit),
    { id: 'crawl-next', disabled: true });
  const sizeSelect = el('select', { id: 'crawl-rows-per-page', onchange: () => changeSize() }, options(pageSizes.map((size) => [size, size])));
  const pageNumber = el('input', { id: 'crawl-page-number', type: 'number', min: 1, step: 1, inputmode: 'numeric' });
  const pageCount = el('span', { id: 'crawl-page-count', class: 'investigation-page-number' });
  pageNumber.setAttribute('aria-describedby', pageCount.id);
  const jump = el('form', { class: 'inventory-page-jump', onsubmit: (event) => {
    event.preventDefault();
    changePage((Number(pageNumber.value) - 1) * limit);
  } }, el('label', { for: pageNumber.id }, t('Page')), pageNumber, pageCount, el('button', { type: 'submit' }, 'Go'));
  const pager = el('nav', { id: 'crawl-pagination', class: 'inventory-pager', 'aria-label': 'Crawl pages', hidden: true },
    el('div', { class: 'inventory-page-size' }, el('label', { for: sizeSelect.id }, t('Rows per page')), sizeSelect),
    el('div', { class: 'inventory-page-controls' }, previous, jump, next));
  const downloads = [
    el('a', { id: 'crawl-inventory-csv', class: 'investigation-download' }, 'Page inventory CSV'),
    el('a', { id: 'crawl-urls-csv', class: 'investigation-download' }, icon('download', 16), 'URL rows CSV'),
    el('a', { id: 'crawl-broken-csv', class: 'investigation-download' }, icon('download', 16), 'HTTP error inlinks CSV'),
  ];
  const inventoryExcel = el('a', { class: 'investigation-download' }, 'Page inventory XLSX');
  const inventoryPdf = el('a', { class: 'investigation-download', hidden: true }, 'Page inventory PDF');
  context.pdfAvailable.then(available => { inventoryPdf.hidden = !available; });
  const exclusions = el('textarea', { rows: 2, placeholder: '/private/**', 'aria-label': 'Exclude sitemap paths' });
  const sitemapLinks = ['XML sitemap ZIP', 'Image sitemap ZIP'].map((name, index) => {
    const link = el('a', { class: 'investigation-download' }, name);
    const update = () => {
      const query = new URLSearchParams(applied);
      query.set('export', index ? 'image-sitemap' : 'sitemap');
      for (const path of exclusions.value.split(/\r?\n/)) if (path.trim()) query.append('exclude', path.trim());
      link.href = endpoint + '?' + query;
    };
    exclusions.addEventListener('input', update);
    return { link, update };
  });
  const exportRange = el('strong', { class: 'inventory-export-range' });
  const exports = el('details', { id: 'crawl-exports', class: 'inventory-exports', hidden: true },
    el('summary', {}, icon('download', 16), t('Export'), icon('chevronDown', 15)),
    el('div', { class: 'investigation-downloads' }, exportRange, inventoryExcel, inventoryPdf, downloads,
      el('label', { class: 'field' }, 'Exclude sitemap paths, one pattern per line', exclusions),
      sitemapLinks.map(item => item.link),
      el('small', {}, 'Uses filtered, verified pages on this origin. Image exports require verified image checks. See coverage.json for exclusions and gaps. No automatic upload.')));
  const grid = createInventoryTable({
    renderUrl: inventoryUrl, renderStatus: httpStatus, renderIndexability: indexability,
    sourceLabel: discovery, measurementLabel: (value) => discoveryMeasurements[value], onSort(key, direction) {
      const query = withSearch(desired);
      query.set('sort', key);
      query.set('order', direction);
      loadList(query);
    },
  });
  const toolbar = el('div', { class: 'inventory-controls-bar' }, searchForm,
    el('div', { class: 'inventory-actions' }, filterToggle, grid.controls));
  const insights = selectionEvidence(endpoint, () => applied, context.result.url ?? context.audit?.startUrl);
  const prompts = promptReview(endpoint, () => applied);
  const inspections = !context.retained && inspectionBatch(context.base, () => applied);
  const social = socialMetadata(context, () => applied, rememberList);
  const related = el('div', { class: 'inventory-links' });
  if (!context.retained) related.append(el('a', { href: '#crawl-comparison' }, icon('compare', 16), t('Compare crawl URLs')));
  if (context.architectureAvailable) related.append(el('a', { href: siteArchitectureHref() }, icon('scope-crawl', 16), t('Open Site Architecture')));
  const crawlHeading = heading(t('Crawl Explorer'));
  crawlHeading.append(related);
  const charts = distributions(endpoint, () => applied, inventoryUrl);
  const utilities = el('div', { class: 'inventory-tools' },
    disclosure(t('AI content review'), prompts.form, { id: 'ai-content-review' }), insights.root, social.root);
  utilities.append(redirectPanel(endpoint,()=>applied,context.result.url || context.audit?.startUrl || location.origin));
  if (!context.retained) {
    utilities.append(disclosure(t('Performance, Google data and local files'), [
      performancePanel(context, () => applied, inventoryUrl),
      analyticsPanel(endpoint, () => applied, inventoryUrl),
      disclosure(t('URL inspection'), inspections.form, { id: 'inspection-batch' }),
      disclosure(t('Find orphan pages'), () => landingPageCrawl(context), { id: 'landing-pages' }),
      disclosure(t('URL evidence · Local files'), () => localEvidence(context.base, () => applied), { id: 'crawl-evidence' }),
    ]));
  }
  const tablePanel = el('section', { class: 'investigation-results', 'aria-labelledby': 'crawl-results-title' },
    toolbar, grid.settings, filters, activeFilters, utilities, charts,
    el('div', { class: 'investigation-results-head' },
      el('div', { class: 'inventory-range' },
        el('h3', { id: 'crawl-results-title', tabindex: '-1' }, t('URL inventory')), notice, membership, retry), exports),
    rowsArea, pager);
  const invalid = disclosure('Invalid input rows', null, { id: 'crawl-invalid' });
  invalid.hidden = true;
  const back = el('a', { class: 'investigation-back', href: '#crawl-explorer', id: 'crawl-return' },
    icon('chevron', 16), el('span', {}, 'Back to URL list'));
  const evidence = el('div', { class: 'panel investigation-inspector-content' });
  const inspector = el('div', { id: 'crawl-url-view', class: 'investigation-inspector', hidden: true }, back, evidence);

  roster.append(crawlHeading, tablePanel, dimensions, discoveryCoverage, invalid);
  section.append(roster, inspector);
  host.replaceChildren(section);

  let applied = new URLSearchParams();
  let desired = new URLSearchParams();
  let offset = 0;
  let limit = readPageSize();
  sizeSelect.value = String(limit);
  let coverage = context.result.extras?.crawlIndex?.coverage;
  let rosterStarted = false;
  let total;
  let listController;
  let searchTimer;
  let evidenceController;
  let selectedUrl;
  let detailOrigin;
  let detailRule;
  let opener;
  let renderedTitle;

  let shared, sharedLayout, updateShare;
  if (!context.retained) {
    // Only closed enumerations and bounded numbers travel in a shared URL.
    const options = new Map(advanced.filter(([,c])=>c.tagName==='SELECT')
      .map(([,c])=>[c.name, [...c.options].map(o=>o.value).filter(Boolean)]));
    options.set('source', Object.keys(discoveryNames));
    options.set('sort', inventoryKeys);
    options.set('order', ['asc','desc']);
    options.set('orphans',['true']);
    const safe = (key,value) => options.get(key)?.includes(value) ||
      (key==='status' && /^[1-5]\d{2}$/.test(value)) ||
      (['maxDepth','minInlinks'].includes(key) && /^\d{1,5}$/.test(value) && Number(value)<=10000);
    const preview = el('div',{class:'stack'});
    const share = disclosure(t('Share page view'), preview);
    utilities.append(share);
    const refresh = () => {
      const url = new URL(location.pathname, location.origin);
      url.hash = 'crawl-explorer';
      const params = new URLSearchParams([...applied].filter(([key,value])=>safe(key,value)));
      params.set('columns',grid.preferences().visible.join(','));
      url.searchParams.set('view',params.toString());
      const text = el('input',{readonly:true,value:url.href,'aria-label':'View link'});
      const status = el('span',{role:'status'});
      preview.replaceChildren(el('p',{},'Same dashboard and saved audit access required. Free-text searches and private filters are omitted.'),
        el('code',{},[...params].map(([k,v])=>k+' = '+v).join(' · ')),text,
        button('Copy view link', async()=>{
          try { await navigator.clipboard.writeText(text.value); status.textContent=t('Copied'); }
          catch { text.select(); status.textContent='Copy the selected link manually.'; }
        }),status);
    };
    updateShare = () => { if (share.open) refresh(); };
    share.ontoggle = updateShare;
    grid.settings.addEventListener('change',()=>{if(share.open)refresh();});
    const raw = new URLSearchParams(location.search).get('view');
    if (raw !== null && location.hash==='#crawl-explorer') {
      const query = new URLSearchParams(raw.slice(0,2000));
      const visible = (query.get('columns')||'').split(',');
      const valid = raw.length<=2000 && query.getAll('columns').length===1 && visible.includes('url')
        && visible.every(k=>inventoryKeys.includes(k));
      query.delete('columns');
      if (valid && [...query].every(([k,v])=>safe(k,v) && query.getAll(k).length===1)) {
        shared={query,visible};
      } else {
        roster.prepend(el('p',{role:'alert'},'Shared view unavailable. A column or filter is invalid. Showing the saved report.'));
      }
    }
  }

  const segmentStatus = el('p', { class: 'muted', role: 'status' });
  const segmentName = el('input', { id: 'segment-name', maxlength: 60, type: 'text' });
  const segmentList = el('select', { id: 'segment-list' });
  const withLayout = el('input', { type: 'checkbox' });
  const profile = context.result.run?.siteProfile;
  const bind = el('input', { type: 'checkbox' });
  const site = safeAddress(context.result.url ?? context.audit?.startUrl);
  const key = site && 'sonjoo.inventory.segments.' + new URL(site).origin;
  const segments = () => savedSegments(key);
  const allowed = new Set(['q', 'sort', 'order', orphan.name, ...advanced.map(([, control]) => control.name)]);
  function refreshSegments(selected = '') {
    const choices = segments().filter((entry) => !entry.profile || entry.profile === profile?.id);
    segmentList.replaceChildren(...options([['', 'Choose a segment'], ...choices.map((entry) =>
      [entry.name, entry.name + (entry.profile ? ' · ' + profile.name : '') + (entry.columns ? ' · view' : '')])]));
    segmentList.value = selected;
  }
  function storeSegments(entries, selected) {
    try {
      localStorage.setItem(key, JSON.stringify(entries));
      refreshSegments(selected);
      segmentStatus.textContent = selected ? 'Saved on this browser.' : 'Segment removed.';
    } catch { segmentStatus.textContent = 'Browser storage unavailable. The current filters still work.'; }
  }
  function saveSegment() {
    const name = segmentName.value.trim();
    const entries = segments();
    if (!name || entries.some((entry) => entry.name === name)) {
      segmentStatus.textContent = 'Enter a unique segment name for this site.';
      return;
    }
    if (entries.length >= 50) {
      segmentStatus.textContent = 'Remove a segment before saving more than 50 for this site.';
      return;
    }
    entries.push({ name, query: applied.toString(), profile: bind.checked ? profile?.id : null,
      columns: withLayout.checked ? grid.preferences() : null, size: withLayout.checked ? limit : null });
    storeSegments(entries, name);
  }
  function useSegment() {
    const entry = segments().find((item) => item.name === segmentList.value && (!item.profile || item.profile === profile?.id));
    if (!entry) return;
    const query = new URLSearchParams();
    for (const [key, value] of new URLSearchParams(entry.query)) if (allowed.has(key)) query.set(key, value);
    loadFiltersFrom(query);
    loadList(query, 0, pageSizes.includes(entry.size) ? entry.size : limit, entry.columns);
  }
  if (site) refreshSegments();
  if (site) utilities.prepend(disclosure(t('Saved segments and views'), el('div', { class: 'investigation-stack' },
    el('p', { class: 'muted' }, 'Save applied filters for this site in this browser. Segments may overlap. Apply filters before saving.'),
    el('div', { class: 'investigation-filter-fields' }, field('Segment name', segmentName),
      el('label', {}, withLayout, ' Include columns and page size'),
      profile && el('label', {}, bind, ' Only for profile ' + profile.name),
      button('Save segment', saveSegment)),
    el('div', { class: 'investigation-filter-fields' }, field('Saved segment', segmentList),
      button('Apply segment', useSegment), button('Remove segment', () => {
        if (segmentList.value) storeSegments(segments().filter((entry) => entry.name !== segmentList.value), '');
      })), segmentStatus)));

  function readPageSize() {
    try {
      const saved = Number(localStorage.getItem(pageSizeKey));
      if (pageSizes.includes(saved)) return saved;
    } catch { /* A restricted browser can still use the inventory. */ }
    return pageSize;
  }

  function filterKey(query) {
    const filters = new URLSearchParams(query);
    filters.delete('sort');
    filters.delete('order');
    return filters.toString();
  }

  function withSearch(query) {
    const updated = new URLSearchParams(query);
    const value = search.value.trim();
    if (value) updated.set('q', value);
    else updated.delete('q');
    return updated;
  }

  function changePage(pageOffset) {
    if (rowsArea.hasAttribute('aria-busy') || !Number.isInteger(pageOffset) || pageOffset < 0 || pageOffset >= total) return;
    const query = withSearch(applied);
    loadList(query, query.get('q') === applied.get('q') ? pageOffset : 0);
  }

  function changeSize() {
    const size = Number(sizeSelect.value);
    if (!pageSizes.includes(size)) return;
    try { localStorage.setItem(pageSizeKey, String(size)); } catch {}
    loadList(withSearch(desired), 0, size);
  }

  function loadFiltersFrom(query) {
    search.value = query.get('q') ?? '';
    for (const [, control] of advanced) control.value = query.get(control.name) ?? '';
    orphan.checked = query.has(orphan.name);
  }

  function renderActiveFilters() {
    const tags = {
      q: (value) => `Search “${value}”`,
      path: (value) => `Path contains ${value}`,
      status: (value) => `HTTP ${value}`,
      statusClass: (value) => statusClasses[value],
      indexability: (value) => indexabilityNames[value] ?? value,
      source: (value) => discoveryNames[value] ?? value,
      canonical: (value) => `Canonical contains ${value}`,
      canonicalState: (value) => `Canonical · ${canonicalStates[value]}`,
      titleState: (value) => `Title · ${metadataStates[value]}`,
      descriptionState: (value) => `Meta description · ${metadataStates[value]}`,
      h1State: (value) => `H1 · ${metadataStates[value]}`,
      measurement: (value) => discoveryMeasurements[value] ?? t('Unmeasured'),
      contentType: (value) => `Content type contains ${value}`,
      maxDepth: (value) => `Crawl scheduling depth ≤ ${value}`,
      minInlinks: (value) => `Inlinking pages ≥ ${value}`,
      urlRegex: (value) => 'URL regex · ' + value,
      extractionName: (value) => 'Extraction · ' + value,
      extractionValue: (value) => 'Value · ' + value,
      orphans: () => 'Orphan candidates',
    };
    activeFilters.replaceChildren(...[...applied].filter(([key]) => Object.hasOwn(tags, key)).map(([key, value]) => {
      const label = tags[key](value);
      const remove = button(label, () => {
        const query = withSearch(desired);
        query.delete(key);
        if (key.startsWith('extraction')) {
          query.delete('extractionName');
          query.delete('extractionValue');
        }
        loadFiltersFrom(query);
        loadList(query);
      }, { 'aria-label': `Remove filter: ${label}`, class: 'investigation-filter-tag' });
      remove.append(icon('close', 13));
      return el('li', {}, remove);
    }));
    activeFilters.hidden = !activeFilters.childElementCount;
  }

  function renderRoster(data) {
    const rows = items(data.rows);
    const tableElement = grid.render(rows, { sort: applied.get('sort') ?? 'url', direction: applied.get('order') ?? 'asc' });
    if (rowsArea.firstElementChild !== tableElement) rowsArea.replaceChildren(tableElement);
    const filtered = Boolean(filterKey(applied));
    const empty = rowsArea.querySelector('.inventory-empty');
    if (rows.length) empty?.remove();
    else {
      const message = filtered
        ? t('No URLs match this search and filters.') : t('No URLs were recorded for this crawl.');
      if (empty) empty.textContent = message;
      else rowsArea.append(el('p', { class: 'inventory-empty investigation-empty' }, message));
    }
    const end = offset + rows.length;
    const first = offset + 1;
    const range = first === end ? quantity(first) : isolateLtr(`${quantity(first)}–${quantity(end)}`);
    notice.textContent = total
      ? t(total === 1 ? 'Showing {range} of {count} URL' : 'Showing {range} of {count} URLs', { range, count: quantity(total) })
      : t('0 URLs');
    membership.hidden = data.population == null || !filtered;
    membership.textContent = membership.hidden ? '' :
      quantity(total) + ' of ' + quantity(data.population) + ' inventory URLs selected, ' + quantity(data.measured) + ' measured';
    const pages = Math.ceil(total / limit);
    sizeSelect.value = String(limit);
    pageNumber.value = String(offset / limit + 1);
    pageNumber.max = Math.max(1, pages);
    pageCount.textContent = `of ${quantity(pages)}`;
    jump.hidden = pages <= 1;
    previous.hidden = next.hidden = pages <= 1;
    pager.hidden = total === 0;
    previous.disabled = offset === 0;
    next.disabled = end >= total;
    for (const [i, kind] of ['inventory', 'urls', 'broken-inlinks'].entries()) {
      const query = new URLSearchParams(applied);
      query.set('export', kind);
      downloads[i].href = `${endpoint}?${query}`;
    }
    const exportQuery = new URLSearchParams(applied);
    exportQuery.set('export', 'inventory');
    exportQuery.set('format', 'xlsx');
    inventoryExcel.href = `${endpoint}?${exportQuery}`;
    exportQuery.set('format', 'pdf');
    inventoryPdf.href = `${endpoint}?${exportQuery}`;
    for (const item of sitemapLinks) item.update();
    exportRange.textContent = 'Inventory export · ' + quantity(total) + (total === 1 ? ' matching URL' : ' matching URLs') + ' across all pages';
    exports.hidden = !rows.length;
    renderActiveFilters();
  }

  function rememberList() {
    if (location.hash !== '#crawl-explorer' && !location.hash.startsWith('#crawl-explorer?')) return;
    // Keep chart links shareable, but keep custom filters private to this history entry.
    const hash = location.hash === '#crawl-explorer?' + applied ? location.hash : '#crawl-explorer';
    const route = new URL(location.href);
    route.searchParams.delete('view');
    route.hash = hash;
    history.replaceState({ selection: applied.toString(), offset, limit, social: social.state(),
      sharedLayout: sharedLayout && grid.preferences() }, '', route);
    updateShare?.();
  }

  async function loadList(query = applied, pageOffset = 0, pageLimit = Number(sizeSelect.value), layout = null) {
    if (!section.isConnected) return;
    clearTimeout(searchTimer);
    listController?.abort();
    const controller = new AbortController();
    listController = controller;
    desired = new URLSearchParams(query);
    charts.open = false;
    for (const item of utilities.querySelectorAll('details')) {
      if (item.ontoggle) item.open = false;
    }
    const previouslyFocused = document.activeElement;
    rowsArea.setAttribute('aria-busy', 'true');
    retry.hidden = true;
    exports.inert = true;
    const filtersChanged = filterKey(query) !== filterKey(applied);
    prompts.controls.inert = filtersChanged;
    notice.textContent = 'Loading crawl URLs…';
    const params = new URLSearchParams(query);
    params.set('limit', pageLimit);
    params.set('offset', pageOffset);
    try {
      const data = await api(`${endpoint}?${params}`, { signal: controller.signal });
      if (listController !== controller) return;
      if (total == null) {
        coverage = data.coverage;
        const scope = { sitemap: t('XML sitemap'), list: 'Submitted URLs', linked: t('Linked pages') }[data.scope?.mode] ?? t('Unknown');
        source.append(...options(items(data.sources).map((value) => [value, discoveryNames[value] ?? value])));
        source.value = query.get('source') ?? '';
        dimensions.replaceChildren(definitionList([
          [t('Crawl scope'), scope],
          [t('Pages checked'), quantity(coverage?.measured)],
          [t('Pages attempted'), quantity(coverage?.attempted)],
          [t('In-scope pages not fetched'), quantity(coverage?.notFetched)],
        ], 'investigation-scope-values'), el('p', { class: 'muted investigation-coverage-note' },
          t('The URL inventory can include discovered URLs outside the checked scope.')));
        if (coverage?.resourceMismatches?.length) {
          dimensions.append(el('details', {}, el('summary', {}, 'Resource MIME mismatches'),
            el('p', { class: 'muted' }, 'Crawl sample of up to 24 resources and five referring paths each. Resources with hidden queries are excluded.'),
            table(['Requested', 'Final URL', 'Expected', 'Received', 'Referring pages'],
              coverage.resourceMismatches.map(row => [row.requestedUrl ?? row.url, row.url, row.expectedType, row.contentType, row.pages.join(' · ') || 'See page details']),
              { label: 'Resource MIME mismatches' })));
        }
        dimensions.hidden = false;
        const discovery = coverage?.discovery;
        const enabledSources = ['sitemap', 'javascript'].filter((value) => discovery?.[value]?.enabled === true);
        enabledSources.push(...['gsc', 'ga4'].filter(source => discovery?.bySource?.[source]?.eligible > 0));
        if (enabledSources.length) {
          const rows = [[t('Unique URLs'), discovery], ...enabledSources.map((value) => [discoveryNames[value], discovery.bySource?.[value]])];
          const notes = [];
          if (discovery.sitemap.enabled && !discovery.sitemap.complete) {
            notes.push('XML sitemap discovery was incomplete. Some sitemap URLs may be missing from the inventory.');
          }
          if (discovery.javascript.pagesUnmeasured > 0) {
            notes.push(`JavaScript discovery was unavailable on ${quantity(discovery.javascript.pagesUnmeasured)} eligible pages.`);
          }
          discoveryCoverage.replaceChildren(table([t('Discovery coverage'), t('Eligible'), t('Measured'), t('Unmeasured')],
            rows.map(([name, counts]) => [name, quantity(counts?.eligible), quantity(counts?.measured), quantity(counts?.unmeasured)]),
            { label: 'URL discovery coverage' }),
            ...notes.map((note) => el('p', { class: 'muted investigation-coverage-note' }, note)));
          discoveryCoverage.hidden = false;
        }
        const invalidRows = items(data.invalidRows);
        if (invalidRows.length) {
          invalid.querySelector('summary span').textContent = `Invalid input rows (${quantity(invalidRows.length)})`;
          invalid.querySelector('.investigation-disclosure-body').replaceChildren(pagedTable(
            ['Row', 'Submitted value', 'Reason'], invalidRows,
            (row) => [row.row, row.value || '(empty)', row.reason], 'Invalid input rows'));
          invalid.hidden = false;
        }
      }
      const changed = applied.toString() !== query.toString();
      const savedSocial = total == null && history.state?.social;
      if (layout) grid.restore(layout);
      [applied, offset, total, limit] = [query, pageOffset, data.total, pageLimit];
      renderRoster(data);
      if (savedSocial) social.restore(savedSocial);
      rememberList();
      markSelected();
      if (changed) {
        insights.refresh();
        if (inspections) inspections.reset();
        if (filtersChanged) prompts.reset();
        else prompts.reorder();
        if (!savedSocial) social.refresh();
        context.crawlSelection = applied;
        context.refreshComparison?.();
      }
      const resultsTitle = byIdIn(host, 'crawl-results-title');
      if ([previous, next].includes(previouslyFocused)) {
        updateFocus(previouslyFocused, previouslyFocused.disabled ? resultsTitle : previouslyFocused);
      } else if (previouslyFocused?.classList.contains('investigation-filter-tag') || previouslyFocused === retry) {
        updateFocus(previouslyFocused, resultsTitle);
      }
    } catch (error) {
      if (listController !== controller) return;
      const previousAvailable = total != null;
      notice.textContent = previousAvailable
        ? `Could not update the URL list. Previous results are shown. ${error.message}` : error.message;
      retry.textContent = 'Retry loading URLs';
      retry.onclick = () => loadList(query, pageOffset, pageLimit, layout);
      retry.hidden = false;
      previous.disabled = offset === 0;
      next.disabled = !previousAvailable || offset + limit >= total;
      sizeSelect.value = String(limit);
      exports.hidden = !rowsArea.querySelector('tbody > tr');
      if (previouslyFocused !== search) updateFocus(previouslyFocused, retry);
    } finally {
      if (listController === controller) {
        rowsArea.removeAttribute('aria-busy');
        exports.inert = prompts.controls.inert = false;
      }
    }
  }

  function focusDetail() {
    if (detailRule || detailOrigin === 'search-console') {
      const issues = evidence.querySelector('.url-detail-issue[data-selected] h4') ?? byIdIn(evidence, 'crawl-url-findings-title');
      if (issues) {
        issues.tabIndex = -1;
        issues.focus({ preventScroll: true });
        issues.scrollIntoView({ block: detailRule ? 'start' : 'center' });
        return;
      }
    }
    focusItem(renderedTitle ?? byIdIn(evidence, 'crawl-url-title'));
  }

  function markSelected() {
    for (const anchor of rowsArea.querySelectorAll('[data-crawl-url]')) {
      if (anchor.dataset.crawlUrl === selectedUrl) anchor.setAttribute('aria-current', 'location');
      else anchor.removeAttribute('aria-current');
    }
  }

  async function inspect(url, focus) {
    evidenceController?.abort();
    const controller = new AbortController();
    evidenceController = controller;
    selectedUrl = url;
    renderedTitle = null;
    const row = [...rowsArea.querySelectorAll('[data-crawl-url]')].find(item => item.dataset.crawlUrl === url);
    if (inspector.hidden || row === document.activeElement) opener = row;
    markSelected();
    roster.hidden = !rosterStarted || Boolean(detailOrigin);
    inspector.hidden = false;
    inspector.scrollTop = 0;
    const pending = el('h2', { id: 'crawl-url-title', tabindex: '-1' }, 'Loading URL evidence…');
    evidence.replaceChildren(pending);
    evidence.setAttribute('aria-busy', 'true');
    if (focus) focusItem(pending);
    const getDetail = (params = {}) => api(`${endpoint}?${new URLSearchParams({ url, view: 'detail', ...params })}`,
      { signal: controller.signal });
    try {
      const [{ renderUrlDetail }, detail] = await Promise.all([import('./url-detail.js'), getDetail()]);
      // Validation can point to an issue beyond the first page. Keep only the matching page.
      if (detailRule && detail.findings?.state === 'measured') {
        let page = detail.findings;
        for (let offset = 0; page.items.length && offset < page.total; offset += page.items.length) {
          if (offset) page = await getDetail({ section: 'findings', offset });
          if (page.items.some(issue => issue.ruleId === detailRule)) {
            detail.findings = { ...page, offset };
            break;
          }
        }
      }
      if (evidenceController !== controller || controller.signal.aborted) return;
      const shouldFocus = focus && [pending, document.body].includes(document.activeElement);
      renderedTitle = renderUrlDetail(evidence, detail, {
        context, selectedRule: detailRule,
        coverage, renderStatus: httpStatus, renderIndexability: indexability,
        sourceLabel: discovery, measurementLabel: (value) => discoveryMeasurements[value],
        canonicalLabel: (value) => canonicalStates[value],
        ruleHref: context.ruleHref, urlHref: (next) => urlDetailHref(next, detailOrigin),
        loadSection: (section, offset, limit) => getDetail({ section, offset, limit }),
      });
      if (shouldFocus) focusDetail();
    } catch (error) {
      if (evidenceController !== controller || controller.signal.aborted) return;
      pending.textContent = 'URL evidence unavailable';
      evidence.append(el('p', { class: 'investigation-notice investigation-problem', role: 'alert' }, error.message),
        button('Retry opening URL', () => inspect(url, true)));
    } finally {
      if (evidenceController === controller) evidence.removeAttribute('aria-busy');
    }
  }

  function openHash(hash, focus = true) {
    const detailRoute = urlDetailRoute(hash);
    if (detailRoute) {
      const { url, from, ruleId } = detailRoute;
      const validationId = from?.startsWith('validation-') && from.slice('validation-'.length);
      const ruleChanged = detailRule !== ruleId;
      detailRule = ruleId;
      if (from !== detailOrigin) {
        detailOrigin = from;
        for (const link of evidence.querySelectorAll('[data-related-url]')) {
          link.href = urlDetailHref(link.dataset.relatedUrl, from);
        }
      }
      back.href = validationId ? reportHref(validationId) + '#fix-validation' : from ? '#' + from : '#crawl-explorer';
      back.querySelector('span').textContent = validationId ? 'Back to validation' : from === 'search-console' ? 'Back to Search Console'
        : from?.startsWith('fix-') ? 'Back to prioritized fixes'
        : (from === 'site-architecture' || from?.startsWith('site-architecture?'))
          ? 'Back to Site Architecture' : from ? 'Back to all checks' : 'Back to URL list';
      if (url === selectedUrl && !ruleChanged && (renderedTitle || evidence.hasAttribute('aria-busy'))) {
        if (focus) focusDetail();
      } else {
        inspect(url, focus);
      }
      return true;
    }
    const returning = !inspector.hidden;
    if (returning) {
      evidenceController?.abort();
      inspector.hidden = true;
      evidence.removeAttribute('aria-busy');
      roster.hidden = false;
      selectedUrl = null;
      renderedTitle = null;
      markSelected();
    }
    if (shared) {
      const {query,visible} = shared;
      shared = null;
      rosterStarted = true;
      loadFiltersFrom(query);
      sharedLayout = {visible};
      loadList(query,0,limit,sharedLayout);
      return true;
    }
    const drill = /^crawl-explorer\?(statusClass|indexability)=([a-z0-9-]+)$/.exec(hash);
    const chart = drill && Object.hasOwn(drill[1] === 'statusClass' ? statusClasses : indexabilityNames, drill[2]);
    const saved = history.state;
    if (total == null) sharedLayout = saved?.sharedLayout;
    rosterStarted = true;
    const selection = new URLSearchParams(chart ? { [drill[1]]: drill[2] } : saved?.selection ?? applied);
    for (const key of [...selection.keys()]) if (!allowed.has(key)) selection.delete(key);
    const start = Number.isSafeInteger(saved?.offset) && saved.offset >= 0 ? saved.offset : chart ? 0 : offset;
    const size = pageSizes.includes(saved?.limit) ? saved.limit : limit;
    if (chart || saved?.selection != null || total == null) {
      clearTimeout(searchTimer);
      loadFiltersFrom(selection);
    }
    if (total == null || rowsArea.hasAttribute('aria-busy') || applied.toString() !== selection.toString()
        || offset !== start || limit !== size) loadList(selection, start, size, total == null ? sharedLayout : null);
    else rememberList();
    if (chart && !returning) {
      if (focus) focusItem(byIdIn(host, 'crawl-results-title'));
      return true;
    }
    if (returning) {
      if (focus) focusItem(opener?.isConnected ? opener : byIdIn(host, 'crawl-results-title'));
      return true;
    }
    return false;
  }

  inspector.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.defaultPrevented || event.target.closest('dialog, details[open]')) return;
    event.preventDefault();
    back.click();
  });

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const query = withSearch(desired);
    for (const [, control] of advanced) query.delete(control.name);
    query.delete(orphan.name);
    for (const [key, value] of new FormData(form)) if (value.trim()) query.set(key, value.trim());
    loadList(query);
  });
  form.addEventListener('reset', (event) => {
    event.preventDefault();
    const query = withSearch(desired);
    for (const [, control] of advanced) query.delete(control.name);
    query.delete(orphan.name);
    loadFiltersFrom(query);
    loadList(query);
  });
  search.addEventListener('input', () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => loadList(withSearch(desired)), 220);
  });
  searchForm.addEventListener('submit', (event) => {
    event.preventDefault();
    clearTimeout(searchTimer);
    loadList(withSearch(desired));
  });
  return openHash;
}

function byIdIn(host, id) {
  return host.querySelector('#' + id);
}

function reportOption(report) {
  const date = formatDate(report.startedAt);
  const score = historyScoreNote(report) ?? (Number.isFinite(report.overallScore)
    ? `${quantity(report.overallScore)}/100` : t('No score'));
  return [
    date !== '—' ? date : '',
    report.auditId,
    report.startUrl ?? report.domain,
    score,
    scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion),
  ].filter(Boolean).join(' · ');
}

function profileDifferences(settings) {
  const values = items(settings);
  if (!values.length) return null;
  const toggles = ['Core Web Vitals', 'sitemap-only scope', 'sitemap discovery', 'JavaScript URL discovery',
    'mobile parity', 'simulated interaction', 'crawl delay override', 'staging mode', 'robots policy',
    'robots crawl delay policy', 'external link checks'];
  const units = {
    'request timeout': 'ms', 'crawl time limit': 's', 'crawl request delay': 'ms', 'per-host request delay': 'ms',
    'maximum retry delay': 'ms', 'external link timeout': 'ms', 'external link cache lifetime': 'days',
  };
  function measurementValue(setting, value) {
    if (value === 'true' || value === 'false') {
      if (setting === 'crawl mode') return value === 'true' ? t('Website crawl') : t('Single page');
      if (toggles.includes(setting)) return value === 'true' ? t('Enabled') : t('Disabled');
    }
    return Object.hasOwn(units, setting) && /^\d+$/.test(value) ? `${value} ${units[setting]}` : display(value);
  }
  return disclosure('Measurement differences', pagedTable(['Setting', t('Previous'), 'Current'], values,
    ({ option, previous, current }) => [option === 'crawl mode' ? t('Audit scope') : option,
      measurementValue(option, previous), measurementValue(option, current)], 'Measurement differences'),
  { size: values.length, open: true });
}

function coverageComparison(before, after) {
  return table(['Crawl coverage', t('Previous'), 'Current'], [
    [t('Pages checked'), quantity(before?.measured), quantity(after?.measured)],
    [t('Pages attempted'), quantity(before?.attempted), quantity(after?.attempted)],
    [t('Not fetched'), quantity(before?.notFetched), quantity(after?.notFetched)],
  ], { label: 'Crawl coverage comparison' });
}

function crawlDiffAddress(url, reportId = '') {
  const report = reportId ? reportHref(reportId) : '';
  return el('a', { class: 'investigation-address', href: report + urlDetailHref(url) }, url);
}

function crawlFieldValue(key, value) {
  if (key === 'indexability') return indexabilityNames[value] ?? display(value);
  if (['finalUrl', 'canonical'].includes(key)) return address(value);
  return display(value);
}

function changedInlinks({ before, after }) {
  return el('div', { class: 'investigation-inlink-change' },
    ...[['Previous inlinks', items(before)], ['Current inlinks', items(after)]].map(([label, links]) => disclosure(
      label, () => pagedTable(['Source URL', 'Anchor text', t('Type')], links, (link) => [
        address(link.sourceUrl), link.anchor || '—', link.linkType,
      ], label), { size: links.length })));
}

function crawlDifference(row, baselineId) {
  const fields = Object.entries(row.fields ?? {});
  const url = crawlDiffAddress(row.url);
  const fieldRows = fields.filter(([key]) => key !== 'inlinks');
  const links = fields.find(([key]) => key === 'inlinks');
  return el('div', { class: 'investigation-changed-url' }, url,
    row.baselineUrl && el('p', {}, 'Baseline · ', crawlDiffAddress(row.baselineUrl, baselineId)),
    row.incomplete && el('p', {}, 'Measurement missing on one or both sides. Changes are unconfirmed.'),
    fieldRows.length > 0 && table(['Property', t('Previous'), 'Current'], fieldRows.map(([key, { before, after }]) => [
      crawlFields[key] ?? key, crawlFieldValue(key, before), crawlFieldValue(key, after),
    ]), { label: 'Changed URL properties' }),
    links && changedInlinks(links[1]));
}

function structuredDataEvidence(row) {
  const { before, after } = row;
  const previous = before?.entities;
  const current = after?.entities;
  if (row.schemaState === 'unverified') {
    const reason = (value) => {
      if (value && typeof value === 'object') return quantity(Object.keys(value).length) + ' recorded';
      return { invalid: 'Invalid JSON-LD', limited: 'Capture limit reached', ambiguous: 'Ambiguous identity' }[value] ?? 'Missing capture';
    };
    return el('p', {}, 'Previous · ', reason(previous), '. Current · ', reason(current), '. Changes cannot be confirmed.');
  }

  const keys = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])];
  const difference = (a, b, key) => {
    if (!Object.hasOwn(a, key)) return 'Added';
    if (!Object.hasOwn(b, key)) return 'Removed';
    return JSON.stringify(a[key]) === JSON.stringify(b[key]) ? 'Unchanged' : 'Modified';
  };
  const entities = keys(previous, current).map(key => [key, difference(previous, current, key)]);
  if (!entities.length) return el('p', {}, 'Neither page contained JSON-LD.');
  entities.sort(([, a], [, b]) => Number(a === 'Unchanged') - Number(b === 'Unchanged'));
  const result = el('div', { class: 'comparison-rows' });
  const select = el('select', { id: 'comparison-entity', onchange: show },
    options(entities.map(([key, change]) => [key, change + ' · ' + key])));
  function show() {
    const a = previous[select.value] ?? {};
    const b = current[select.value] ?? {};
    const value = (item, key) => Object.hasOwn(item, key)
      ? el('bdi', {}, JSON.stringify(item[key])) : el('span', { class: 'muted' }, 'Absent');
    result.replaceChildren(table(['Property', t('Change'), t('Previous'), 'Current'],
      keys(a, b).map(key => [el('bdi', {}, key), difference(a, b, key), value(a, key), value(b, key)]),
      { label: 'JSON-LD properties' }));
  }
  show();
  return el('div', { class: 'investigation-stack' }, field('JSON-LD entity', select), result);
}

function contentEvidence(row, returnTo) {
  const sample = (label, observation) => el('div', {}, el('h4', {}, label, observation?.limited && ' · Partial'),
    el('p', { dir: 'auto' }, observation?.text == null ? 'Missing capture' : observation.text || 'Empty body'));
  const title = el('h3', { tabindex: '-1' }, 'Content evidence');
  return el('section', { class: 'investigation-stack comparison-review' }, title,
    el('div', { class: 'investigation-picker' }, el('bdi', {}, row.url), button('Back to results', () => focusItem(returnTo))),
    el('div', { class: 'comparison-samples' }, sample('Previous body', row.before), sample('Current body', row.after)),
    el('h4', {}, t('Structured data')), structuredDataEvidence(row));
}

function contentComparison(context, params) {
  const query = new URLSearchParams(params);
  query.set('view', 'content');
  const review = el('div', { class: 'comparison-detail' });
  function showRow(row) {
    const inspect = button(t('Review'), () => {
      review.replaceChildren(contentEvidence(row, inspect));
      focusItem(review.querySelector('h3'), 'start');
    }, { 'aria-label': 'Review content for ' + row.url });
    const delta = row.wordDelta;
    const percent = value => value !== 0 && Math.abs(value) < 0.1
      ? (value < 0 ? '−' : '') + '<0.1%' : quantity(Math.round(value * 10) / 10) + '%';
    const words = Number.isFinite(delta)
      ? (delta > 0 ? '+' : '') + quantity(delta) + (row.wordPercent == null ? '' : ' (' + percent(row.wordPercent) + ')') : t('Unavailable');
    const text = row.textState === 'changed' ? (row.textPercent ? percent(row.textPercent) + ' changed' : 'Changed')
      : { unchanged: 'Unchanged', incomplete: t('Partial'), missing: 'Not recorded', incompatible: 'Different extraction methods' }[row.textState];
    return [
      el('div', { class: 'investigation-rule' }, crawlDiffAddress(row.url),
        row.url !== row.baselineUrl && crawlDiffAddress(row.baselineUrl, params.get('against'))),
      quantity(row.before?.words), quantity(row.after?.words),
      el('div', {}, words, delta != null && row.wordScope !== 'same' && el('p', { class: 'muted' },
        row.wordScope === 'different' ? 'Different counting methods' : 'Counting method unknown')),
      text, { changed: 'Changed', unchanged: 'Unchanged', unverified: 'Unverified' }[row.schemaState], inspect,
    ];
  }
  return disclosure('Content changes by URL', () => comparisonTable({
    label: 'Matched page content', endpoint: context.base + '/crawl', query, review,
    help: 'Words count main content. Text change estimates the share of unmatched adjacent tokens in the body. Enable “Save text for content analysis” in both crawls to compare body text and JSON-LD.',
    controls: [
      ['contentFilter', 'Content filter', [['', 'All matched URLs'], ['gained', 'Words gained'], ['lost', 'Words lost'],
        ['unmeasured', 'Missing word count'], ['text', 'Body text changed'], ['incomplete', 'No comparable body text'],
        ['schema', 'JSON-LD changed'], ['unverified', 'Unverified JSON-LD']]],
      ['contentSort', 'Order pages by', [['url', 'URL'], ['gain', 'Most words gained'], ['loss', 'Most words lost'], ['text', 'Largest text change']]],
    ],
    columns: [t('Page'), 'Previous words', 'Current words', 'Difference', 'Body text', 'JSON-LD', 'Evidence'],
    render: showRow,
  }));
}

function crawlComparison(data, baselineId, context, params) {
  const added = items(data.added);
  const removed = items(data.removed);
  const changed = items(data.changed);
  const groups = [
    ['Changed URLs', changed, row => crawlDifference(row, baselineId)],
    ['Added URLs', added, url => crawlDiffAddress(url)],
    ['Removed URLs', removed, url => crawlDiffAddress(url, baselineId)],
  ];
  const totals = el('div', { class: 'comparison-totals' });
  const panels = el('div', { class: 'investigation-findings' });
  let first = true;
  for (const [label, rows, render] of groups) {
    const column = rows === changed ? 'URL and recorded differences' : 'URL';
    const panel = disclosure(label, () => pagedTable([column], rows, row => [render(row)], label),
      { size: rows.length, open: first && rows.length > 0 });
    const summary = panel.querySelector('summary');
    const content = [el('span', {}, label), el('strong', {}, quantity(rows.length))];
    totals.append(rows.length ? button([...content, icon('chevronDown', 15)], () => {
      panel.open = true;
      summary.focus({ preventScroll: true });
      summary.scrollIntoView({ block: 'start' });
    }) : el('div', {}, content));
    if (rows.length) first = false;
    panels.append(panel);
  }
  return el('div', { class: 'investigation-stack' },
    totals,
    data.coverage?.after?.segment && el('p', { class: 'muted' },
      'Matching URLs (baseline → current) · ' + ['before', 'after'].map((side) => {
        const { members, population } = data.coverage[side].segment;
        return quantity(members) + ' of ' + quantity(population);
      }).join(' → ') + '. Membership is evaluated separately in each crawl.'),
    data.mapping && el('p', { class: 'muted' },
      'Only saved URLs are compared. Added and removed mean unmatched after mapping. Missing observations cannot confirm a regression. ',
      data.comparable ? 'Mapped scope and recorded settings agree.' : 'Scope or scoring settings differ or are unknown. Treat differences as observations.'),
    data.stagingExposure?.length > 0 && disclosure('Staging exposure · baseline as staging', () =>
      el('div', {}, el('p', {}, 'Potential risk at 85% or higher text similarity. Requires captured text on both sites. Search indexing is unverified.'),
        pagedTable(['Staging','Production','Assessment','Similarity','HTTP','Final URL','Canonical','Directives'], data.stagingExposure,
          item => [item.baseline,item.current,item.state,item.similarity == null ? t('Unknown') : item.similarity.toFixed(1)+'%',
            item.evidence.status,item.evidence.finalUrl,item.evidence.canonical,item.evidence.directives?.join(', ')], 'Mapped staging exposure'))),
    data.ambiguous?.length > 0 && disclosure('Ambiguous baseline URLs', () =>
      pagedTable(['URL'], data.ambiguous, url => [crawlDiffAddress(url, baselineId)], 'Ambiguous baseline URLs'),
      { size: data.ambiguous.length }),
    contentComparison(context, params),
    data.scopeChanged && el('p', { class: 'investigation-notice' },
      'Crawl scope differs. Added and removed URLs can reflect what each crawl covered.'),
    el('div', { class: 'comparison-breakdown' }, panels,
      el('div', { class: 'investigation-findings' }, coverageComparison(data.coverage?.before, data.coverage?.after),
        profileDifferences(data.settings))));
}

function auditSummary(previous, current, delta, coverage, scoringModelChanged) {
  const summary = (report, measured) => [
    el('a', { class: 'investigation-address', href: reportHref(report.auditId) }, report.startUrl ?? report.domain),
    el('span', { class: 'investigation-audit-metadata' }, formatDate(report.startedAt), ' · ', report.auditId,
      report.pagesAudited != null ? ` · ${quantity(report.pagesAudited)} checked` : '',
      ' · ' + (historyScoreNote(report) ?? (measured ? `${quantity(report.overallScore)}/100` : t('No score'))),
      ' · ' + scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion)),
  ];
  const bothMeasured = coverage.previousScoreMeasured && coverage.currentScoreMeasured;
  return definitionList([
    [t('Baseline audit'), summary(previous, coverage.previousScoreMeasured)],
    ['Current audit', summary(current, coverage.currentScoreMeasured)],
    ['Score difference', Number.isFinite(delta) ? signedChange(delta)
      : scoringModelChanged || bothMeasured ? 'Not comparable' : t('No score')],
  ], 'investigation-audit-strip');
}

function changeGroups(rows, previous, current, groups) {
  const firstPopulated = groups.find(([key]) => items(rows?.[key]).length)?.[0];
  const evidenceLink = (audit, row, phase) => el('a', {
    href: `${reportHref(audit.auditId)}#finding-${encodeURIComponent(row.ruleId)}`,
    'aria-label': `${phase} evidence for ${row.ruleName ?? row.ruleId}`,
  }, phase);
  const outcome = (status) => statusPill(...(ruleOutcomes[status] ?? [status ?? t('Not measured'), '']));
  return el('div', { class: 'investigation-findings investigation-rule-differences' }, groups.map(([key, label]) => {
    const changes = items(rows?.[key]);
    return disclosure(label, () => pagedTable(['Rule', t('Previous'), 'Current', 'Evidence'], changes, (row) => {
      const evidence = el('div', { class: 'investigation-evidence-links' },
        row.from && evidenceLink(previous, row, t('Previous')),
        row.to && evidenceLink(current, row, 'Current'));
      return [
        el('div', { class: 'investigation-rule' },
          el('strong', {}, row.ruleName ?? row.ruleId),
          el('code', {}, row.ruleId),
          row.message && el('span', {}, row.message),
          el('div', { class: 'investigation-rule-compact' }, evidence.cloneNode(true))),
        outcome(row.from), outcome(row.to), evidence,
      ];
    }, label), { size: changes.length, open: key === firstPopulated });
  }));
}

function comparisonTable({ label, help, endpoint, query, controls, columns, render, review }) {
  const status = el('p', { role: 'status', class: 'investigation-result-status' });
  const output = el('div', { class: 'comparison-rows' });
  const previous = button(t('Previous'), () => load(offset - pageSize));
  const next = button(t('Next'), () => load(offset + pageSize));
  const pager = el('div', { class: 'investigation-picker' }, previous, next);
  const fields = controls.map(([name, title, choices]) => {
    const select = el('select', { id: 'compare-' + name, name, onchange: () => load(0) }, options(choices));
    return field(title, select);
  });
  let revision = 0;
  let offset = 0;
  async function load(start) {
    const current = ++revision;
    const params = new URLSearchParams(query);
    for (const control of fields) {
      const select = control.querySelector('select');
      params.set(select.name, select.value);
    }
    params.set('offset', start);
    const paging = pager.contains(document.activeElement);
    review?.replaceChildren();
    status.textContent = 'Comparing saved evidence…';
    output.replaceChildren();
    pager.hidden = true;
    try {
      const data = await api(endpoint + '?' + params);
      if (revision !== current) return;
      if (data.available === false) {
        status.textContent = 'One report lacks individual URL findings. Compare the rule summaries below.';
        return;
      }
      offset = start;
      const end = offset + data.rows.length;
      status.textContent = data.total
        ? quantity(offset + 1) + '–' + quantity(end) + ' of ' + quantity(data.total)
        : 'No matches. Choose another filter or baseline.';
      if (data.rows.length) output.append(table(columns, data.rows.map(row => render(row, params)), { label }));
      pager.hidden = data.total <= pageSize;
      previous.disabled = offset === 0;
      next.disabled = end >= data.total;
      if (paging && document.activeElement === document.body) focusItem(output.querySelector('.table-scroll'));
    } catch (error) {
      if (revision !== current) return;
      status.textContent = 'Could not compare the saved evidence. ' + error.message;
      output.append(button(t('Retry'), () => load(start)));
    }
  }
  load(0);
  return el('div', { class: 'investigation-stack comparison-results' }, el('p', { class: 'muted' }, help),
    el('div', { class: 'investigation-picker' }, fields), status, output, pager, review);
}

function findingComparison(context, data) {
  const names = {
    new: 'New', persistent: 'Persistent', resolved: 'Resolved',
    unverified: 'Not re-evaluated', unconfirmed: 'No comparable baseline',
  };
  function evidence(row, audit, side) {
    const entry = row[side];
    if (!entry) return 'No unique observation';
    return el('div', { class: 'investigation-rule' },
      el('a', { href: reportHref(audit.auditId) + '#finding-' + encodeURIComponent(row.ruleId),
        'aria-label': side + ' evidence for ' + row.ruleId + ' on ' + row.url },
      ruleOutcomes[entry.status]?.[0] ?? entry.status),
      el('bdi', {}, entry.message));
  }
  return disclosure('Findings by URL', () => comparisonTable({
    label: 'Findings by URL', endpoint: context.base + '/compare',
    query: { against: data.previous.auditId, view: 'findings' },
    help: 'Only a recorded pass for the same rule, URL and scoring model confirms a resolution. Site-wide checks stay in the rule summary.',
    controls: [['change', 'Finding change', [['', 'All changes'], ...Object.entries(names)]]],
    columns: ['Page and rule', t('Change'), t('Previous'), 'Current'],
    render: row => [
      el('div', { class: 'investigation-rule' },
        el('strong', {}, row.current?.ruleName ?? row.previous?.ruleName ?? row.ruleId),
        el('bdi', {}, row.url)),
      names[row.change], evidence(row, data.previous, 'previous'), evidence(row, data.current, 'current'),
    ],
  }));
}

function auditComparison(data, context) {
  const { previous, current } = data;
  const settings = items(data.measurementDifferences);
  const coverage = data.comparisonCoverage;
  const categoryScore = (score, state) => {
    if (Number.isFinite(score)) {
      if (state === 'incomplete') return `${quantity(score)} (provisional)`;
      if (score < 0 || score > 100 || !coverage.comparable) return quantity(score);
      const bar = el('span', { class: 'bucket-line' });
      bar.style.width = score + '%';
      return el('span', { class: 'comparison-score' }, el('span', { class: 'bucket-track', 'aria-hidden': 'true' }, bar), quantity(score));
    }
    if (state === 'evidence-only') return 'Evidence only';
    if (state === 'not-applicable') return t('Not applicable');
    return state === 'not-selected' ? t('Not selected') : t('Not measured');
  };
  const categoryRows = items(data.categoryDeltas).map((row) => [
    row.categoryName, categoryScore(row.previousScore, row.previousState),
    categoryScore(row.currentScore, row.currentState), signedChange(row.delta),
  ]);
  const evidence = {
    changed: [...items(data.evidenceChanges?.regressed), ...items(data.evidenceChanges?.improved)],
    added: items(data.evidenceChanges?.added),
    removed: items(data.evidenceChanges?.removed),
  };
  const comparable = coverage.comparable;
  let notice = '';
  if (data.scoringModelChanged) notice = 'Scoring models differ. Each audit shows its recorded results.';
  else if (coverage.scopeDiffers) notice = 'Audit scope differs. Use matching scope and settings to verify changes.';
  else if (!coverage.settingsRecorded) notice = 'At least one audit has no recorded settings. Rerun both with matching settings to compare scores.';
  else if (settings.some(({ material }) => material)) notice = 'Measurement settings differ. Use matching settings to verify changes.';
  else if (coverage.comparable && data.scoreDelta == null) {
    notice = coverage.previousScoreMeasured && coverage.currentScoreMeasured
      ? 'The audits scored different categories. Compare the category scores and their coverage.'
      : 'At least one audit has no scored results. Open its findings to check measurement coverage.';
  }
  return el('div', { class: 'investigation-stack' },
    notice && el('p', { class: 'investigation-notice' }, notice),
    data.engineChanged && el('p', { class: 'investigation-notice' },
      `Audit engine changed from ${previous.engineVersion} to ${current.engineVersion}.`),
    auditSummary(previous, current, data.scoreDelta, coverage, data.scoringModelChanged),
    findingComparison(context, data),
    el('div', { class: 'comparison-breakdown' },
      el('div', { class: 'investigation-findings' },
        el('h3', {}, comparable ? 'Rule changes' : 'Rule result differences'),
        changeGroups(data.rules, previous, current, [
          ['regressed', comparable ? 'Regressed rules' : 'Worse recorded outcomes'],
          ['improved', comparable ? 'Improved rules' : 'Better recorded outcomes'],
          ['added', 'Newly measured'], ['removed', 'No longer measured'],
        ]),
        Object.values(evidence).some((rows) => rows.length) && el('div', { class: 'investigation-findings' },
          el('h3', {}, 'Advisory evidence changes'), changeGroups(evidence, previous, current, [
            ['changed', 'Changed observations'], ['added', 'New observations'], ['removed', 'Observations no longer available'],
          ]))),
      el('div', { class: 'investigation-findings' }, profileDifferences(settings), el('h3', {}, 'Category scores'),
        table([t('Category'), t('Previous'), 'Current', 'Difference'], categoryRows, { label: 'Category score changes' }))));
}

function createComparison(context, crawl, selection = () => []) {
  const kind = crawl ? 'crawl' : 'compare';
  const selectorId = crawl ? 'crawl-against' : 'audit-against';
  const outputId = crawl ? 'crawl-changes' : 'audit-changes';
  const currentDomain = context.audit?.domain;
  const placeholder = el('option', { value: '' }, t(crawl ? 'Choose a saved crawl' : 'Choose a saved audit'));
  const noBaseline = t(crawl ? 'Save another crawl to compare.' : 'Save another audit to compare.');
  const select = el('select', { id: selectorId, disabled: true }, placeholder);
  const groups = {
    same: el('optgroup', { label: 'Same domain' }),
    other: el('optgroup', { label: currentDomain ? 'Other domains' : 'Saved reports' }),
  };
  const mapping = el('textarea', { id: 'crawl-url-map', rows: 2, maxlength: 4096,
    placeholder: 'https://staging.example.org/test/ https://example.org/' });
  const mapPanel = crawl && disclosure(t('Map authorized staging and production URLs'), () =>
    el('div', {}, field('Baseline and current URL pairs', mapping),
      el('p', {}, 'One space-separated pair per line, up to 16. Use trailing slashes for directories. Leave empty for exact URLs. No sites are contacted.'),
      button('Apply URL mapping', loadSelected)));
  const selectField = field(crawl ? t('Baseline crawl') : t('Baseline audit'), select);
  const more = button('Load more reports', loadArchive, { hidden: true });
  const listStatus = el('p', { class: 'investigation-result-status', role: 'status' });
  const defaultFeedback = el('div', { class: 'investigation-default-feedback' });
  const comparisonStatus = el('p', { class: 'sr-only', role: 'status' });
  const output = el('div', { id: outputId, class: 'investigation-comparison-output' });
  const content = el('div', { class: 'investigation-stack' },
    el('div', { class: 'investigation-baseline-controls' }, el('div', { class: 'investigation-picker' }, selectField, more),
      listStatus, defaultFeedback), mapPanel, comparisonStatus, output);
  const root = el('div', { class: 'investigation-audit-comparison' }, content);
  const added = new Set();
  let archiveOffset = 0;
  let loading = false;
  let started;
  let selectedByUser = false;
  let noEarlierAudit = false;
  let comparisonRequest = 0;

  function showBaselineHint() {
    if (!noEarlierAudit || selectedByUser) return;
    comparisonStatus.textContent = added.size ? 'No earlier audit for this domain. Choose a baseline from your saved reports.' : '';
    defaultFeedback.replaceChildren();
    if (added.size) defaultFeedback.append(el('p', { class: 'investigation-result-status', 'aria-hidden': 'true' },
      comparisonStatus.textContent));
  }

  function addReports(reports) {
    for (const audit of reports) {
      if (!audit.auditId || audit.auditId === context.id || added.has(audit.auditId)
        || (crawl && !audit.hasCrawlInventory)) continue;
      const group = currentDomain && currentDomain === audit.domain ? groups.same : groups.other;
      group.append(el('option', { value: audit.auditId }, reportOption(audit)));
      if (!groups.same.isConnected && groups.same.children.length) select.insertBefore(groups.same, groups.other.isConnected ? groups.other : null);
      if (!groups.other.isConnected && groups.other.children.length) select.append(groups.other);
      added.add(audit.auditId);
    }
    select.disabled = !added.size;
  }

  async function loadArchive() {
    if (loading) return;
    loading = true;
    const active = document.activeElement === more;
    more.setAttribute('aria-disabled', 'true');
    listStatus.textContent = 'Loading saved reports…';
    const query = new URLSearchParams({ status: 'completed', includeValidation: 'false', limit: archivePageSize, offset: archiveOffset });
    try {
      const reports = await api('/api/audits?' + query);
      addReports(reports);
      archiveOffset += reports.length;
      more.hidden = reports.length < archivePageSize;
      more.textContent = 'Load more reports';
      listStatus.textContent = !added.size && more.hidden ? noBaseline : '';
      showBaselineHint();
      if (active && more.hidden) updateFocus(more, select);
    } catch (error) {
      listStatus.textContent = 'Could not load saved reports. ' + error.message;
      more.textContent = 'Retry loading reports';
      more.hidden = false;
    } finally {
      more.removeAttribute('aria-disabled');
      loading = false;
    }
  }

  function showResult(data, params) {
    if (crawl) {
      output.replaceChildren(definitionList([
        [t('Baseline crawl'), el('a', { href: reportHref(select.value) + '#crawl-explorer' }, select.selectedOptions[0].textContent)],
        ['Current crawl', el('a', { href: '#crawl-explorer' }, reportOption(context.audit))],
      ], 'investigation-audit-strip'), crawlComparison(data, select.value, context, params));
    } else output.replaceChildren(auditComparison(data, context));
    comparisonStatus.textContent = crawl ? 'Crawl comparison ready.' : 'Audit comparison ready.';
  }

  async function loadSelected() {
    const request = ++comparisonRequest;
    const against = select.value;
    if (!root.closest('[hidden]')) {
      const comparison = { kind, against, label: select.selectedOptions[0].textContent,
        selection: new URLSearchParams(selection()).toString(), mapping: mapping.value };
      history.replaceState({ comparison }, '');
    }
    const active = document.activeElement;
    output.replaceChildren();
    if (!against) {
      comparisonStatus.textContent = '';
      output.removeAttribute('aria-busy');
      return;
    }
    comparisonStatus.textContent = 'Running comparison…';
    output.append(el('p', { class: 'investigation-result-status', 'aria-hidden': 'true' },
      comparisonStatus.textContent));
    output.setAttribute('aria-busy', 'true');
    try {
      const params = new URLSearchParams(selection());
      params.set('against', against);
      if (crawl && mapping.value.trim()) {
        const pairs = mapping.value.trim().split(/\n+/).map(line => line.trim().split(/\s+/));
        if (pairs.some(pair => pair.length !== 2)) throw Error('Provide two absolute URLs on each line.');
        params.set('urlMap', JSON.stringify(pairs));
      }
      const data = await api(context.base + '/' + kind + '?' + params);
      if (request !== comparisonRequest) return;
      showResult(data, params);
      if (active?.dataset.comparisonRetry) updateFocus(active, select);
    } catch (error) {
      if (request !== comparisonRequest) return;
      comparisonStatus.textContent = '';
      const retry = button('Retry comparison', loadSelected, { dataset: { comparisonRetry: 'true' } });
      output.replaceChildren(el('p', { role: 'alert', class: 'investigation-notice investigation-problem' }, error.message), retry);
      if (active?.dataset.comparisonRetry) updateFocus(active, retry);
    } finally {
      if (request === comparisonRequest) output.removeAttribute('aria-busy');
    }
  }

  async function loadDefault() {
    if (crawl) return;
    const active = document.activeElement;
    comparisonStatus.textContent = 'Finding the preceding audit for this domain…';
    defaultFeedback.replaceChildren(el('p', { class: 'investigation-result-status', 'aria-hidden': 'true' },
      comparisonStatus.textContent));
    try {
      const data = await api(`${context.base}/compare`);
      if (!data.previous || selectedByUser) return;
      addReports([data.previous]);
      if (listStatus.textContent === noBaseline) listStatus.textContent = '';
      select.value = data.previous.auditId;
      showResult(data);
    } catch (error) {
      if (selectedByUser) return;
      if (error.status === 404 && error.message === 'No earlier audit of this domain') {
        noEarlierAudit = true;
        showBaselineHint();
      } else {
        comparisonStatus.textContent = '';
        const retry = button('Retry finding previous audit', loadDefault);
        defaultFeedback.replaceChildren(
          el('p', { role: 'alert', class: 'investigation-notice investigation-problem' }, error.message), retry);
        if (active?.textContent === retry.textContent) updateFocus(active, retry);
      }
      return;
    }
    if (active?.textContent === 'Retry finding previous audit') updateFocus(active, select);
    defaultFeedback.replaceChildren();
  }

  select.addEventListener('change', () => {
    selectedByUser = true;
    defaultFeedback.replaceChildren();
    loadSelected();
  });
  function start() {
    const saved = history.state?.comparison;
    if (!started && saved?.kind === kind && saved.against) {
      select.append(el('option', { value: saved.against, selected: true }, saved.label));
      added.add(saved.against);
      selectedByUser = true;
      if (crawl) {
        context.crawlSelection = new URLSearchParams(saved.selection);
        mapping.value = saved.mapping;
        if (mapping.value) mapPanel.open = true;
      }
      started = Promise.all([loadArchive(), loadSelected()]);
    }
    started ??= Promise.all([loadArchive(), loadDefault()]);
    return started;
  }
  return { root, start, refresh() { if (select.value) loadSelected(); } };
}

export async function renderComparison(host, context, crawl) {
  const compare = createComparison(context, crawl, () => crawl ? context.crawlSelection : undefined);
  if (crawl) context.refreshComparison = compare.refresh;
  const title = crawl ? heading(t('Compare crawl URLs'), t('Pages filters apply to each crawl separately. Removed URLs may still exist outside the selection.'))
    : heading(t('Compare audits'));
  host.replaceChildren(title, compare.root);
  if (!crawl && !context.retained) host.insertBefore(compareSites(context),compare.root);
  await compare.start();
}
