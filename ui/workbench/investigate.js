import { api, savedSegments, el, formatDate, historyScoreNote, icon, reportHref, safeAddress, scoringModelLabel, siteArchitectureHref, table, urlDetailHref, urlDetailRoute } from './core.js';
import { createInventoryTable } from './inventory.js';

const indexabilityNames = {
  indexable: 'Indexable',
  noindex: 'Noindex',
  'robots-blocked': 'Blocked by robots.txt',
  'canonical-elsewhere': 'Canonical elsewhere',
  redirect: 'Redirect',
  'redirect-loop': 'Redirect loop',
  'http-status': 'HTTP status',
  'non-html': 'Non-HTML or empty',
  'not-fetched': 'Not fetched',
};

const discoveryNames = {
  entry: 'Starting URL',
  link: 'Internal link',
  sitemap: 'Sitemap',
  javascript: 'JavaScript link',
  import: 'URL list',
  redirect: 'Redirect',
  canonical: 'Canonical declaration',
};
const discoveryMeasurements = {
  measured: 'Measured',
  'not-fetched': 'Not fetched',
  'fetch-failed': 'Fetch failed',
  'redirect-policy-blocked': 'Redirect destination blocked by crawl policy',
  'depth-limit': 'Beyond the crawl depth limit',
  filtered: 'Excluded by crawl URL filters',
  'robots-blocked': 'Blocked by robots.txt',
  nofollow: 'Only discovered through nofollow links',
};
const canonicalStates = { self: 'Self-referencing', other: 'Points elsewhere', missing: 'Missing', unmeasured: 'Unmeasured' };
const metadataStates = { present: 'Present', missing: 'Missing', unmeasured: 'Unmeasured' };
const statusClasses = { '2xx': '2xx Success', '3xx': '3xx Redirect', '4xx': '4xx Client error', '5xx': '5xx Server error', none: 'No HTTP response' };
const pageSizes = [25, 50, 100];
const pageSizeKey = 'sonjoo.inventory.page-size';

const ruleOutcomes = {
  pass: ['Passed', 'ok'],
  warn: ['Warning', 'warning'],
  fail: ['Failed', 'danger'],
  'not-measured': ['Not measured', ''],
};

const crawlFields = {
  title: 'Title', metaDescription: 'Meta description', h1: 'First H1', h1Count: 'H1 count',
  depth: 'Scheduling depth', linkDistance: 'Link distance', reachability: 'Reachability', internalOutlinkCount: 'Internal outlinks',
  status: 'HTTP status',
  finalStatus: 'Final HTTP status',
  finalUrl: 'Final URL',
  canonical: 'Canonical',
  indexability: 'Indexability',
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

function focusItem(item) {
  if (!item || !item.isConnected || item.closest('[hidden]')) return;
  item.focus({ preventScroll: true });
  item.scrollIntoView({ block: 'nearest', inline: 'nearest' });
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
  if (row.status == null && row.finalStatus == null) return statusPill('Not fetched');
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
    indexabilityNames[row.indexability] ?? row.indexability ?? 'Unknown');
}

function discovery(row) {
  return items(row.sources).map((source) => discoveryNames[source] ?? source).join(', ');
}

function inventoryUrl(url) {
  return el('a', { class: 'investigation-url-link investigation-address', href: urlDetailHref(url),
    dataset: { crawlUrl: url } }, url);
}

function searchConsole(endpoint, inspectionUrl, showBatch) {
  const file = el('input', { id: 'google-client', type: 'file', accept: '.json' });
  const authorize = el('a', { class: 'button', target: '_blank', rel: 'noopener noreferrer', hidden: true }, 'Sign in with Google');
  const status = el('p', { class: 'investigation-result-status', role: 'status' });
  const property = el('select', { id: 'google-property', required: true });
  const start = el('input', { id: 'google-start', type: 'date', required: true });
  const end = el('input', { id: 'google-end', type: 'date', required: true });
  const setup = el('div', { class: 'investigation-stack' },
    el('p', {}, 'Choose the JSON file for your Google Cloud Desktop app, then sign in for read-only access for up to one hour. ',
      el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-search-console',
        target: '_blank', rel: 'noopener noreferrer' }, 'How to set up Google access')),
    field('Desktop app JSON', file), authorize);
  const refresh = button('Load properties', () => run({ action: 'properties' }));
  const disconnect = button('Disconnect and revoke access', () => run({ action: 'disconnect' }));
  const analytics = el('form', { class: 'investigation-stack' },
    el('p', { class: 'muted' }, 'Request up to 1,000 top pages for Web search. Google receives the property and dates in Pacific time. URL matching stays local.'),
    el('div', { class: 'evidence-controls' }, field('Start date', start), field('End date', end),
      button('Import Search Analytics', null, { type: 'submit' })));
  const selectedUrl = el('output', { class: 'investigation-address', for: inspectionUrl.id });
  inspectionUrl.onchange = () => { selectedUrl.textContent = inspectionUrl.value; };
  const inspection = el('form', { class: 'investigation-stack' },
    el('p', { class: 'muted' }, 'URL Inspection retrieves Google’s recorded index data without a live test. Choose a URL from the current inventory page. Google will receive the full URL, including query parameters.'),
    field('URL to send to Google', inspectionUrl), selectedUrl,
    button('Inspect selected URL', null, { type: 'submit' }));
  const tools = el('div', { class: 'investigation-stack', hidden: true }, field('Search Console property', property), analytics, inspection);
  const panel = el('div', { class: 'investigation-stack' }, setup, el('div', { class: 'evidence-controls' }, refresh, disconnect), status, tools);

  function update(data) {
    setup.hidden = Boolean(data.connected);
    refresh.hidden = disconnect.hidden = !data.connected && !data.pending;
    disconnect.textContent = data.connected ? 'Disconnect and revoke access' : 'Cancel connection';
    if (!data.pending) { authorize.hidden = true; authorize.removeAttribute('href'); }
    tools.hidden = !data.properties?.length;
    property.replaceChildren(...options([['', 'Select a property'], ...(data.properties ?? []).map(site => [site, site])]));
  }

  async function run(body) {
    panel.inert = true;
    status.textContent = 'Working…';
    try {
      const data = await api(endpoint, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      if (data.batch) {
        status.textContent = 'Saved to URL evidence below.';
        await showBatch(data.batch);
        return;
      }
      update(data.authorizationUrl ? { pending: true } : data);
      if (data.authorizationUrl) {
        authorize.href = data.authorizationUrl;
        authorize.hidden = false;
      }
      status.textContent = data.pending || data.authorizationUrl ? 'After signing in, return here and load properties.' :
        data.connected ? (data.properties.length ? 'Choose the property for this crawl.' :
          body.action === 'properties' ? 'No verified properties available for this account.' : 'Connected. Load your properties to continue.') :
        body.action === 'disconnect' ? 'Disconnected. Saved evidence remains on this computer.' : '';
    } catch (error) {
      status.textContent = error.message;
      if (error.status === 401 || (body.action === 'disconnect' && error.status === 400)) update({});
    } finally { panel.inert = false; }
  }

  file.onchange = async () => {
    const selected = file.files[0];
    if (!selected) return;
    file.value = '';
    try {
      if (selected.size > 16384) throw new Error();
      const { installed } = JSON.parse(await selected.text());
      if (!installed?.client_id || !installed.client_secret) throw new Error();
      await run({ action: 'connect', installed: { client_id: installed.client_id, client_secret: installed.client_secret } });
    } catch { status.textContent = 'Choose a Desktop app OAuth JSON file up to 16 KiB.'; }
  };
  analytics.onsubmit = (event) => {
    event.preventDefault();
    if (property.reportValidity()) run({ action: 'analytics', property: property.value, start: start.value, end: end.value });
  };
  inspection.onsubmit = (event) => {
    event.preventDefault();
    if (property.reportValidity()) run({ action: 'inspect', property: property.value, url: inspectionUrl.value });
  };
  run({ action: 'status' });
  return panel;
}

function localEvidence(base, inspectionUrl) {
  const endpoint = base + '/evidence';
  const source = el('input', { id: 'evidence-source', required: true, maxlength: 120, placeholder: 'e.g. Sales export' });
  const date = el('input', { id: 'evidence-date', type: 'date', required: true });
  const format = el('select', { id: 'evidence-format' }, options([['csv', 'CSV with URL column'], ['list', 'One URL per line']]));
  const input = el('textarea', { id: 'evidence-input', required: true, rows: 4, spellcheck: false,
    placeholder: 'url,visits\nhttps://example.com/,42' });
  const file = el('input', { id: 'evidence-file', type: 'file', accept: '.csv,.txt' });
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
    field('Paste or review data', input), controls(button('Import evidence', null, { type: 'submit' })));
  const filters = el('form', { class: 'investigation-stack', hidden: true },
    controls(field('Current import', batch), field('Compare with', against), field('Result', outcome), field('Search evidence', search)),
    controls(button('Apply selection', null, { type: 'submit' }), download));
  const snapshot = el('small', { class: 'muted' });
  const csvError = el('p', { id: 'pages-error', role: 'alert' });
  const pages = el('input', { id: 'google-pages', type: 'file', accept: '.csv', required: true,
    'aria-describedby': 'pages-help pages-error' });
  const importPages = button('Import pages', null, { type: 'submit', class: 'primary', disabled: true });
  const csv = el('form', { class: 'investigation-stack' },
    el('p', {}, 'In Search Console, open Performance → Search results. Choose your dates, then Export → Download CSV. Unzip the download and choose Pages.csv.'),
    el('div', { class: 'pages-file' }, field('Pages.csv', pages), importPages),
    csvError, el('small', { id: 'pages-help', class: 'muted' }, 'Use the English export, up to 1,000 rows and 1 MiB. The file stays on this computer.'));
  pages.onchange = () => {
    csvError.textContent = '';
    pages.removeAttribute('aria-invalid');
    importPages.disabled = !pages.files.length;
  };
  csv.onsubmit = async (event) => {
    event.preventDefault();
    const file = pages.files[0];
    if (!file) return;
    csvError.textContent = '';
    pages.removeAttribute('aria-invalid');
    importPages.disabled = pages.disabled = method.disabled = true;
    importPages.textContent = 'Importing…';
    try {
      const saved = await save({ format: 'search-console', input: await readFile(file) });
      csv.reset();
      await load(saved);
    } catch (error) {
      pages.setAttribute('aria-invalid', 'true');
      csvError.textContent = error.message;
    } finally {
      method.disabled = pages.disabled = false;
      importPages.textContent = 'Import pages';
      importPages.disabled = !pages.files.length;
      if (csvError.textContent) pages.focus();
    }
  };

  const connection = el('div', { id: 'search-console', hidden: true });
  const method = el('fieldset', { class: 'google-method' },
    el('legend', {}, 'How would you like to add Google Search Console data?'),
    el('label', {}, el('input', { type: 'radio', name: 'google-method', value: 'csv', checked: true }),
      'Import Pages.csv', el('small', {}, 'Use a saved export without signing in.')),
    el('label', {}, el('input', { type: 'radio', name: 'google-method', value: 'connect' }),
      'Connect to Google Search Console', el('small', {}, 'Choose dates and inspect URLs. Requires Google Cloud setup.')));
  method.onchange = (event) => {
    csv.hidden = event.target.value !== 'csv';
    connection.hidden = !csv.hidden;
    if (!connection.hidden && !connection.childElementCount) {
      connection.append(searchConsole(base + '/search-console', inspectionUrl, load));
    }
  };
  const other = el('details', { class: 'other-evidence' }, el('summary', {}, 'Import another CSV or URL list'), upload);
  const root = el('div', { class: 'investigation-filter-form' }, method, csv, connection, other, filters, message, snapshot, results);

  async function readFile(selected) {
    if (selected.size > 1024 * 1024) throw new Error('Choose a file up to 1 MiB.');
    try {
      return new TextDecoder('utf-8', { fatal: true }).decode(await selected.arrayBuffer());
    } catch { throw new Error('Choose a UTF-8 text file. Unzip the download first.'); }
  }

  file.onchange = async () => {
    const selected = file.files[0];
    if (!selected) return;
    input.value = '';
    try {
      input.value = await readFile(selected);
      format.value = /\.csv$/i.test(selected.name) ? 'csv' : 'list';
      message.textContent = 'Review the data before importing.';
    } catch (error) { message.textContent = error.message; }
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
      against.replaceChildren(...options([['', 'No comparison'], ...choices]));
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

function selectionEvidence(endpoint, selection) {
  const view = el('select', { id: 'selection-view' }, options([
    ['anchors', 'Anchor totals'], ['links', 'Link occurrences'], ['findings', 'Findings by rule'], ['phrases', 'Phrase frequencies'], ['semantic', 'Semantic similarity'],
  ]));
  const source = el('select', { id: 'phrase-source' }, options([
    ['body', 'Visible body sample'], ['title', 'Title'], ['headings', 'Headings'], ['anchors', 'Internal link anchors'],
  ]));
  const size = el('select', { id: 'phrase-length' }, options(['1','2','3','4','5'].map(n => [n,n])));
  size.value = '2';
  const reference = el('input', { type: 'url', placeholder: 'Optional selected URL', id: 'topic-url' });
  const threshold = el('input', { type: 'number', min: 0, max: 1, step: 0.01, value: '0.7', required: true, id: 'topic-threshold' });
  const semantic = el('form', { class: 'investigation-filter-fields' }, field('Compare with', reference), field('Cosine threshold', threshold),
    el('button', { type: 'submit' }, 'Analyze selection'));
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
  const root = disclosure('Anchor text and segment findings', el('div', { class: 'investigation-stack' },
    field('Evidence for selected URLs', view), controls, phrases, semantic, status, results), { id: 'selection-evidence' });
  let active;
  const limit = 25;
  async function load(offset = 0) {
    active?.abort();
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
    semantic.hidden = view.value !== 'semantic';
    if (!semantic.hidden) {
      query.set('threshold', threshold.value);
      if (reference.value) query.set('reference', reference.value);
    }
    controls.hidden = !semantic.hidden || !phrases.hidden || view.value === 'findings';
    if (!controls.hidden) {
      if (quality.value) query.set('quality', quality.value);
      if (kind.value) query.set('linkType', kind.value);
      if (search.value) query.set('anchorSearch', search.value);
    }
    status.textContent = 'Loading selected evidence…';
    results.replaceChildren();
    try {
      const data = await api(endpoint + '?' + query + '&limit=' + limit + '&offset=' + offset, { signal: request.signal });
      if (active !== request) return;
      const c = data.coverage;
      const count = quantity(c.members) + ' of ' + quantity(c.population) + ' URLs selected. ';
      if (c.exact === false) {
        status.textContent = count + 'This aggregate report has no exact page findings.';
        return;
      }
      status.textContent = count + (!semantic.hidden ?
        c.measured + ' embedded, ' + c.missing + ' missing text, ' + c.unsupported + ' unsupported or unknown language, ' + c.unmatched +
        ' without a usable vector, ' + c.limited + ' clipped. Local model SHA-256 ' + c.model + ' (' + c.languages + '). ' +
        'Cosine threshold ' + c.threshold + '. Focus uses the selected centroid. Topic numbers group similar samples and do not establish duplication or rank. ' :
        !phrases.hidden ?
        c.measured + ' recorded, ' + c.missing + ' missing, ' + c.zero + ' with zero phrases, ' + c.limited + ' sample limits reached. ' +
        'Titles and anchors use stored excerpts. Enable text capture for body and headings. Lowercased Unicode words without stemming or language-specific segmentation. Diagnostic only. ' :
        controls.hidden ? 'Exact page failures and warnings only. ' :
        quantity(c.matched) + ' of ' + quantity(c.recorded) + ' recorded links from selected URLs. ' +
        (c.externalRecorded ? 'HTML links and recorded JavaScript links. ' : 'External link coverage unavailable. ') +
        'Text is limited to 200 characters. Generic wording is assessed on English pages. ') +
        quantity(data.total) + ' rows.';
      if (!data.total) return;
      query.set('export', 'csv');
      const rows = data.rows.map((row) => row.map((cell, index) => !index && !cell ? '(empty)' : cell));
      results.append(table(data.columns, rows, { label: view.selectedOptions[0].textContent }),
        el('div', { class: 'investigation-filter-actions' },
          button('Previous evidence', () => load(offset - limit), { disabled: !offset }),
          button('Next evidence', () => load(offset + limit), { disabled: offset + limit >= data.total }),
          el('a', { class: 'investigation-download', href: endpoint + '?' + query }, 'Download evidence CSV')));
    } catch (error) {
      if (active === request && !request.signal.aborted) status.textContent = error.message;
    }
  }
  const refresh = () => load();
  root.addEventListener('toggle', refresh);
  source.onchange = size.onchange = view.onchange = refresh;
  semantic.onsubmit = controls.onsubmit = (event) => { event.preventDefault(); refresh(); };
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
  const index = select('indexability', 'crawl-indexability', 'All outcomes', indexabilityNames);
  const status = el('input', { id: 'crawl-http-status', name: 'status', type: 'text', inputmode: 'numeric',
    pattern: '[1-5][0-9]{2}', maxlength: 3, placeholder: 'e.g. 404' });
  const textFilter = (name, id, placeholder) => el('input', { name, id, type: 'search', maxlength: 200, placeholder });
  const numberFilter = (name, id) => el('input', { name, id, type: 'number', min: 0, max: 10000, step: 1 });
  const advanced = [
    ['Indexability', index], ['HTTP status class', select('statusClass', 'crawl-status-class', 'All status classes', statusClasses)],
    ['HTTP status', status], ['Discovery source', source],
    ['URL regular expression', textFilter('urlRegex', 'crawl-url-regex', '/products/[0-9]+')],
    ['Extraction name', textFilter('extractionName', 'crawl-extraction-name', 'Color')],
    ['Exact extraction value', textFilter('extractionValue', 'crawl-extraction-value', 'Blue')],
    ['Path contains', textFilter('path', 'crawl-path', 'e.g. /products')],
    ['Canonical contains', textFilter('canonical', 'crawl-canonical', 'e.g. example.com')],
    ['Canonical state', select('canonicalState', 'crawl-canonical-state', 'Any state', canonicalStates)],
    ['Title', select('titleState', 'crawl-title-state', 'Any state', metadataStates)],
    ['Meta description', select('descriptionState', 'crawl-description-state', 'Any state', metadataStates)],
    ['H1', select('h1State', 'crawl-h1-state', 'Any state', metadataStates)],
    ['Discovery measurement', select('measurement', 'crawl-measurement', 'Any outcome', {
      ...discoveryMeasurements, unmeasured: 'Unmeasured',
    })],
    ['Content type contains', textFilter('contentType', 'crawl-content-type', 'e.g. text/html')],
    ['Max. scheduling depth', numberFilter('maxDepth', 'crawl-max-depth')],
    ['Min. inlinking pages', numberFilter('minInlinks', 'crawl-min-inlinks')],
  ];
  const search = textFilter('q', 'crawl-search', 'URL, title, description, or H1');
  search.setAttribute('autocomplete', 'off');
  const searchForm = el('form', { class: 'inventory-search', role: 'search', 'aria-label': 'Search inventory' },
    field('Search pages', search));
  const orphan = el('input', { name: 'orphans', type: 'checkbox', value: 'true' });
  const orphanLabel = el('label', { class: 'investigation-checkbox' }, orphan, 'Orphan candidates only');
  const activeFilters = el('ul', { class: 'investigation-filter-tags', id: 'crawl-active-filters', 'aria-label': 'Active filters', hidden: true });
  const form = el('form', { class: 'investigation-filter-form', id: 'crawl-filters' },
    el('div', { class: 'investigation-filter-fields' }, advanced.map(([label, control]) => field(label, control)), orphanLabel),
    el('div', { class: 'investigation-filter-actions' },
      el('button', { type: 'reset' }, 'Clear filters'),
      el('button', { type: 'submit', class: 'primary' }, 'Apply filters')));
  const filters = el('div', { id: 'crawl-filter-panel', hidden: true }, form);
  const filterToggle = button('Filter URLs', () => {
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
  const previous = button('Previous URLs', () => changePage(offset - limit),
    { id: 'crawl-previous', disabled: true });
  const next = button('Next URLs', () => changePage(offset + limit),
    { id: 'crawl-next', disabled: true });
  const sizeSelect = el('select', { id: 'crawl-rows-per-page', onchange: () => changeSize() }, options(pageSizes.map((size) => [size, size])));
  const pageNumber = el('input', { id: 'crawl-page-number', type: 'number', min: 1, step: 1, inputmode: 'numeric' });
  const pageCount = el('span', { id: 'crawl-page-count', class: 'investigation-page-number' });
  pageNumber.setAttribute('aria-describedby', pageCount.id);
  const jump = el('form', { class: 'inventory-page-jump', onsubmit: (event) => {
    event.preventDefault();
    changePage((Number(pageNumber.value) - 1) * limit);
  } }, el('label', { for: pageNumber.id }, 'Page'), pageNumber, pageCount, el('button', { type: 'submit' }, 'Go'));
  const pager = el('nav', { id: 'crawl-pagination', class: 'inventory-pager', 'aria-label': 'Crawl pages', hidden: true },
    el('div', { class: 'inventory-page-size' }, el('label', { for: sizeSelect.id }, 'Rows per page'), sizeSelect),
    el('div', { class: 'inventory-page-controls' }, previous, jump, next));
  const downloads = [
    el('a', { id: 'crawl-inventory-csv', class: 'investigation-download' }, 'Page inventory CSV'),
    el('a', { id: 'crawl-urls-csv', class: 'investigation-download' }, icon('download', 16), 'URL rows CSV'),
    el('a', { id: 'crawl-broken-csv', class: 'investigation-download' }, icon('download', 16), 'Broken-link inlinks CSV'),
  ];
  const inventoryExcel = el('a', { class: 'investigation-download' }, 'Page inventory XLSX');
  const inventoryPdf = context.pdfAvailable ? el('a', { class: 'investigation-download' }, 'Page inventory PDF') : null;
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
  const exports = el('details', { id: 'crawl-exports', class: 'inventory-exports', hidden: true },
    el('summary', {}, icon('download', 16), 'Export'),
    el('div', { class: 'investigation-downloads' }, inventoryExcel, inventoryPdf, downloads,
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
  const tablePanel = el('section', { class: 'panel investigation-results', 'aria-labelledby': 'crawl-results-title' },
    el('div', { class: 'investigation-results-head' },
      el('div', {}, el('h3', { id: 'crawl-results-title', tabindex: '-1' }, 'URL inventory'), notice, membership, retry), exports),
    toolbar, grid.settings, filters, activeFilters, rowsArea, pager);
  const invalid = disclosure('Invalid input rows', null, { id: 'crawl-invalid' });
  invalid.hidden = true;
  const back = el('a', { class: 'investigation-back', href: '#crawl-explorer', id: 'crawl-return' },
    icon('chevron', 16), el('span', {}, 'Back to URL list'));
  const evidence = el('div', { class: 'panel investigation-inspector-content' });
  const inspector = el('div', { id: 'crawl-url-view', class: 'investigation-inspector', hidden: true }, back, evidence);
  const comparison = !context.retained && createComparison(context, true, () => applied);
  const insights = selectionEvidence(endpoint, () => applied);
  const crawlHeading = heading('Crawl Explorer');
  if (context.architectureAvailable) crawlHeading.append(el('a', { class: 'button', href: siteArchitectureHref() }, 'Open Site Architecture'));
  roster.append(crawlHeading, tablePanel, insights.root, dimensions, discoveryCoverage);
  const inspectionUrl = el('select', { id: 'google-url', required: true });
  if (!context.retained) roster.append(disclosure('URL evidence · Local files and Search Console',
    () => localEvidence(context.base, inspectionUrl), { id: 'crawl-evidence' }));
  if (comparison) {
    comparison.root.addEventListener('toggle', () => {
      if (comparison.root.open) comparison.start();
    });
    roster.append(comparison.root);
  }
  roster.append(invalid);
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
  let opener;
  let renderedTitle;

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
  if (site) filters.append(disclosure('Saved segments and views', el('div', { class: 'investigation-stack' },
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
      measurement: (value) => discoveryMeasurements[value] ?? 'Unmeasured',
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
    if (!context.retained) {
      inspectionUrl.replaceChildren(...options([['', 'Select an inventory URL'], ...rows.map(row => [row.url, row.url])]));
      inspectionUrl.onchange?.();
    }
    const tableElement = grid.render(rows, { sort: applied.get('sort') ?? 'url', direction: applied.get('order') ?? 'asc' });
    if (rowsArea.firstElementChild !== tableElement) rowsArea.replaceChildren(tableElement);
    const empty = rowsArea.querySelector('.inventory-empty');
    if (rows.length) empty?.remove();
    else {
      const message = [...applied.keys()].some((key) => key !== 'sort' && key !== 'order')
        ? 'No URLs match this search and filters.' : 'No URLs were recorded for this crawl.';
      if (empty) empty.textContent = message;
      else rowsArea.append(el('p', { class: 'inventory-empty investigation-empty' }, message));
    }
    const end = offset + rows.length;
    const first = offset + 1;
    const range = first === end ? quantity(first) : `${quantity(first)}–${quantity(end)}`;
    notice.textContent = total ? `Showing ${range} of ${quantity(total)} ${total === 1 ? 'URL' : 'URLs'}` : '0 URLs';
    membership.hidden = data.population == null || ![...applied.keys()].some((key) => key !== 'sort' && key !== 'order');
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
    if (inventoryPdf) {
      exportQuery.set('format', 'pdf');
      inventoryPdf.href = `${endpoint}?${exportQuery}`;
    }
    for (const item of sitemapLinks) item.update();
    exports.hidden = !rows.length;
    renderActiveFilters();
  }

  async function loadList(query = applied, pageOffset = 0, pageLimit = Number(sizeSelect.value), layout = null) {
    if (!section.isConnected) return;
    clearTimeout(searchTimer);
    listController?.abort();
    const controller = new AbortController();
    listController = controller;
    desired = new URLSearchParams(query);
    const previouslyFocused = document.activeElement;
    rowsArea.setAttribute('aria-busy', 'true');
    retry.hidden = true;
    notice.textContent = 'Loading crawl URLs…';
    const params = new URLSearchParams(query);
    params.set('limit', pageLimit);
    params.set('offset', pageOffset);
    try {
      const data = await api(`${endpoint}?${params}`, { signal: controller.signal });
      if (listController !== controller) return;
      if (total == null) {
        coverage = data.coverage;
        const scope = data.scope?.mode === 'list' ? 'Submitted URLs' : 'Linked pages';
        source.append(...options(items(data.sources).map((value) => [value, discoveryNames[value] ?? value])));
        dimensions.replaceChildren(definitionList([
          ['Crawl scope', scope],
          ['Pages checked', quantity(coverage?.measured)],
          ['Pages attempted', quantity(coverage?.attempted)],
          ['In-scope pages not fetched', quantity(coverage?.notFetched)],
        ], 'investigation-scope-values'), el('p', { class: 'muted investigation-coverage-note' },
          'The URL inventory can include discovered URLs outside the checked scope.'));
        dimensions.hidden = false;
        const discovery = coverage?.discovery;
        const enabledSources = ['sitemap', 'javascript'].filter((value) => discovery?.[value]?.enabled === true);
        if (enabledSources.length) {
          const rows = [['Unique URLs', discovery], ...enabledSources.map((value) => [discoveryNames[value], discovery.bySource?.[value]])];
          const notes = [];
          if (discovery.sitemap.enabled && !discovery.sitemap.complete) {
            notes.push('XML sitemap discovery was incomplete. Some sitemap URLs may be missing from the inventory.');
          }
          if (discovery.javascript.pagesUnmeasured > 0) {
            notes.push(`JavaScript discovery was unavailable on ${quantity(discovery.javascript.pagesUnmeasured)} eligible pages.`);
          }
          discoveryCoverage.replaceChildren(table(['Discovery coverage', 'Eligible', 'Measured', 'Unmeasured'],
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
      if (layout) grid.restore(layout);
      [applied, offset, total, limit] = [query, pageOffset, data.total, pageLimit];
      renderRoster(data);
      if (changed) {
        insights.refresh();
        if (comparison) comparison.refresh();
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
      if (listController === controller) rowsArea.removeAttribute('aria-busy');
    }
  }

  async function inspect(url, focus) {
    evidenceController?.abort();
    const controller = new AbortController();
    evidenceController = controller;
    selectedUrl = url;
    renderedTitle = null;
    if (!roster.hidden) {
      opener = [...rowsArea.querySelectorAll('[data-crawl-url]')].find((item) => item.dataset.crawlUrl === url);
    }
    roster.hidden = true;
    inspector.hidden = false;
    const pending = el('h2', { id: 'crawl-url-title', tabindex: '-1' }, 'Loading URL evidence…');
    evidence.replaceChildren(pending);
    evidence.setAttribute('aria-busy', 'true');
    if (focus) focusItem(pending);
    const getDetail = (params = {}) => api(`${endpoint}?${new URLSearchParams({ url, view: 'detail', ...params })}`,
      { signal: controller.signal });
    try {
      const [{ renderUrlDetail }, detail] = await Promise.all([import('./url-detail.js'), getDetail()]);
      if (evidenceController !== controller || controller.signal.aborted) return;
      const shouldFocus = focus && [pending, document.body].includes(document.activeElement);
      renderedTitle = renderUrlDetail(evidence, detail, {
        context,
        coverage, renderStatus: httpStatus, renderIndexability: indexability,
        sourceLabel: discovery, measurementLabel: (value) => discoveryMeasurements[value],
        canonicalLabel: (value) => canonicalStates[value],
        ruleHref: context.ruleHref, urlHref: (next) => urlDetailHref(next, detailOrigin),
        loadSection: (section, offset, limit) => getDetail({ section, offset, limit }),
      });
      if (shouldFocus) focusItem(renderedTitle);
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
      const { url, from } = detailRoute;
      if (from !== detailOrigin) {
        detailOrigin = from;
        for (const link of evidence.querySelectorAll('[data-related-url]')) {
          link.href = urlDetailHref(link.dataset.relatedUrl, from);
        }
      }
      back.href = from ? '#' + from : '#crawl-explorer';
      back.querySelector('span').textContent = from?.startsWith('fix-') ? 'Back to Fix queue'
        : (from === 'site-architecture' || from?.startsWith('site-architecture?'))
          ? 'Back to Site Architecture' : from ? 'Back to findings' : 'Back to URL list';
      if (url === selectedUrl && (renderedTitle || evidence.hasAttribute('aria-busy'))) {
        if (focus) focusItem(renderedTitle ?? byIdIn(evidence, 'crawl-url-title'));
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
    }
    if (!rosterStarted) {
      rosterStarted = true;
      loadList();
    }
    if (returning && hash !== 'crawl-comparison') {
      if (focus) focusItem(opener?.isConnected ? opener : byIdIn(host, 'crawl-results-title'));
      return true;
    }
    return false;
  }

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
    ? `${quantity(report.overallScore)}/100` : 'No score');
  return [
    report.startUrl ?? report.domain,
    date !== '—' ? date : '',
    score,
    scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion),
  ].filter(Boolean).join(' · ');
}

function profileDifferences(settings) {
  const values = items(settings);
  if (!values.length) return null;
  const scopeNames = { true: 'Website crawl', false: 'Single page' };
  const measurementValue = (setting, value) => (setting === 'crawl mode' && scopeNames[value]) || display(value);
  return disclosure('Measurement differences', pagedTable(['Setting', 'Previous', 'Current'], values,
    ({ option, previous, current }) => [option === 'crawl mode' ? 'Audit scope' : option,
      measurementValue(option, previous), measurementValue(option, current)], 'Measurement differences'),
  { size: values.length, open: true });
}

function coverageComparison(before, after) {
  return table(['Crawl coverage', 'Previous', 'Current'], [
    ['Pages checked', quantity(before?.measured), quantity(after?.measured)],
    ['Pages attempted', quantity(before?.attempted), quantity(after?.attempted)],
    ['Not fetched', quantity(before?.notFetched), quantity(after?.notFetched)],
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
      label, () => pagedTable(['Source URL', 'Anchor text', 'Type'], links, (link) => [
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
    fieldRows.length > 0 && table(['Property', 'Previous', 'Current'], fieldRows.map(([key, { before, after }]) => [
      crawlFields[key] ?? key, crawlFieldValue(key, before), crawlFieldValue(key, after),
    ]), { label: 'Changed URL properties' }),
    links && changedInlinks(links[1]));
}

function crawlComparison(data, baselineId) {
  const added = items(data.added);
  const removed = items(data.removed);
  const changed = items(data.changed);
  return el('div', { class: 'investigation-stack' },
    definitionList([
      ['Added URLs', quantity(added.length)], ['Removed URLs', quantity(removed.length)], ['Changed URLs', quantity(changed.length)],
    ], 'investigation-count-strip'),
    data.coverage?.after?.segment && el('p', { class: 'muted' },
      'Matching URLs (baseline → current) · ' + ['before', 'after'].map((side) => {
        const { members, population } = data.coverage[side].segment;
        return quantity(members) + ' of ' + quantity(population);
      }).join(' → ') + '. Membership is evaluated separately in each crawl.'),
    data.mapping && el('p', { class: 'muted' },
      'Only saved URLs are compared. Added and removed mean unmatched after mapping. Missing observations cannot confirm a regression. ',
      data.comparable ? 'Mapped scope and recorded settings agree.' : 'Scope or scoring settings differ or are unknown. Treat differences as observations.'),
    data.ambiguous?.length > 0 && disclosure('Ambiguous baseline URLs', () =>
      pagedTable(['URL'], data.ambiguous, url => [crawlDiffAddress(url, baselineId)], 'Ambiguous baseline URLs'),
      { size: data.ambiguous.length }),
    data.scopeChanged && el('p', { class: 'investigation-notice' },
      'Crawl scope differs. Added and removed URLs can reflect what each crawl covered.'),
    coverageComparison(data.coverage?.before, data.coverage?.after), profileDifferences(data.settings),
    el('div', { class: 'investigation-findings' },
      disclosure('Changed URLs', () => pagedTable(['URL and recorded differences'], changed, (row) => [crawlDifference(row, baselineId)],
        'Changed URLs'), { size: changed.length, open: changed.length > 0 }),
      disclosure('Added URLs', () => pagedTable(['URL'], added, (url) => [crawlDiffAddress(url)], 'Added URLs'),
        { size: added.length, open: !changed.length && added.length > 0 }),
      disclosure('Removed URLs', () => pagedTable(['URL'], removed, (url) => [crawlDiffAddress(url, baselineId)], 'Removed URLs'),
        { size: removed.length })));
}

function auditSummary(previous, current, delta, coverage, scoringModelChanged) {
  const summary = (report, measured) => [
    el('a', { class: 'investigation-address', href: reportHref(report.auditId) }, report.startUrl ?? report.domain),
    el('span', { class: 'investigation-audit-metadata' }, formatDate(report.startedAt),
      report.pagesAudited != null ? ` · ${quantity(report.pagesAudited)} checked` : '',
      ' · ' + (historyScoreNote(report) ?? (measured ? `${quantity(report.overallScore)}/100` : 'No score')),
      ' · ' + scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion)),
  ];
  const bothMeasured = coverage.previousScoreMeasured && coverage.currentScoreMeasured;
  return definitionList([
    ['Baseline audit', summary(previous, coverage.previousScoreMeasured)],
    ['Current audit', summary(current, coverage.currentScoreMeasured)],
    ['Score difference', Number.isFinite(delta) ? signedChange(delta)
      : scoringModelChanged || bothMeasured ? 'Not comparable' : 'No score'],
  ], 'investigation-audit-strip');
}

function changeGroups(rows, previous, current, groups) {
  const firstPopulated = groups.find(([key]) => items(rows?.[key]).length)?.[0];
  const evidenceLink = (audit, row, phase) => el('a', {
    href: `${reportHref(audit.auditId)}#finding-${encodeURIComponent(row.ruleId)}`,
    'aria-label': `${phase} evidence for ${row.ruleName ?? row.ruleId}`,
  }, phase);
  const outcome = (status) => statusPill(...(ruleOutcomes[status] ?? [status ?? 'Not measured', '']));
  return el('div', { class: 'investigation-findings investigation-rule-differences' }, groups.map(([key, label]) => {
    const changes = items(rows?.[key]);
    return disclosure(label, () => pagedTable(['Rule', 'Previous', 'Current', 'Evidence'], changes, (row) => {
      const evidence = el('div', { class: 'investigation-evidence-links' },
        row.from && evidenceLink(previous, row, 'Previous'),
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

function auditComparison(data) {
  const { previous, current } = data;
  const settings = items(data.measurementDifferences);
  const coverage = data.comparisonCoverage;
  const categoryScore = (score, state) => {
    if (Number.isFinite(score)) return state === 'incomplete' ? `${quantity(score)} (provisional)` : quantity(score);
    if (state === 'evidence-only') return 'Evidence only';
    if (state === 'not-applicable') return 'Not applicable';
    return state === 'not-selected' ? 'Not selected' : 'Not measured';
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
    profileDifferences(settings),
    el('div', { class: 'investigation-findings' }, el('h3', {}, comparable ? 'Rule changes' : 'Rule result differences'),
      changeGroups(data.rules, previous, current, [
        ['regressed', comparable ? 'Regressed rules' : 'Worse recorded outcomes'],
        ['improved', comparable ? 'Improved rules' : 'Better recorded outcomes'],
        ['added', 'Newly measured'], ['removed', 'No longer measured'],
      ])),
    Object.values(evidence).some((rows) => rows.length) && el('div', { class: 'investigation-findings' },
      el('h3', {}, 'Advisory evidence changes'), changeGroups(evidence, previous, current, [
        ['changed', 'Changed observations'], ['added', 'New observations'], ['removed', 'Observations no longer available'],
      ])),
    el('div', { class: 'investigation-findings' }, el('h3', {}, 'Category scores'),
      table(['Category', 'Previous', 'Current', 'Difference'], categoryRows, { label: 'Category score changes' })));
}

function createComparison(context, crawl, selection = () => []) {
  const kind = crawl ? 'crawl' : 'compare';
  const selectorId = crawl ? 'crawl-against' : 'audit-against';
  const outputId = crawl ? 'crawl-changes' : 'audit-changes';
  const currentDomain = context.audit?.domain;
  const placeholder = el('option', { value: '' }, `Choose a saved ${crawl ? 'crawl' : 'audit'}`);
  const select = el('select', { id: selectorId, disabled: true }, placeholder);
  const groups = {
    same: el('optgroup', { label: 'Same domain' }),
    other: el('optgroup', { label: currentDomain ? 'Other domains' : 'Saved reports' }),
  };
  const mapping = el('textarea', { id: 'crawl-url-map', rows: 2, maxlength: 4096,
    placeholder: 'https://staging.example.org/test/ https://example.org/' });
  const mapPanel = crawl && disclosure('Map authorized staging and production URLs', () =>
    el('div', {}, field('Baseline and current URL pairs', mapping),
      el('p', {}, 'One space-separated pair per line, up to 16. Use trailing slashes for directories. Leave empty for exact URLs. No sites are contacted.'),
      button('Apply URL mapping', loadSelected)));
  const selectField = field(crawl ? 'Baseline crawl' : 'Baseline audit', select);
  const more = button('Load more reports', loadArchive, { hidden: true });
  const listStatus = el('p', { class: 'investigation-result-status', role: 'status' });
  const defaultFeedback = el('div', { class: 'investigation-default-feedback' });
  const comparisonStatus = el('p', { class: 'sr-only', role: 'status' });
  const output = el('div', { id: outputId, class: 'investigation-comparison-output' });
  const content = el('div', { class: 'investigation-stack' },
    el('div', { class: 'investigation-baseline-controls' }, el('div', { class: 'investigation-picker' }, selectField, more),
      listStatus, defaultFeedback), mapPanel, comparisonStatus, output);
  const root = crawl
    ? disclosure('Compare crawls', content, { id: 'crawl-comparison' })
    : el('div', { class: 'investigation-audit-comparison' }, content);
  const added = new Set();
  let archiveOffset = 0;
  let loading = false;
  let started;
  let selectedByUser = false;
  let comparisonRequest = 0;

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
      listStatus.textContent = !added.size && more.hidden ? `Save another ${crawl ? 'crawl' : 'audit'} to compare.` : '';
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

  function showResult(data) {
    output.replaceChildren(crawl ? crawlComparison(data, select.value) : auditComparison(data));
    comparisonStatus.textContent = crawl ? 'Crawl comparison ready.' : 'Audit comparison ready.';
  }

  async function loadSelected() {
    const request = ++comparisonRequest;
    const against = select.value;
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
      showResult(data);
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
      if (listStatus.textContent.startsWith('Save another')) listStatus.textContent = '';
      select.value = data.previous.auditId;
      showResult(data);
    } catch (error) {
      if (selectedByUser) return;
      if (error.status === 404 && error.message === 'No earlier audit of this domain') {
        comparisonStatus.textContent = 'No earlier audit for this domain. Choose a baseline from your saved reports.';
        defaultFeedback.replaceChildren(el('p', { class: 'investigation-result-status', 'aria-hidden': 'true' },
          comparisonStatus.textContent));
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
    started ??= Promise.all([loadArchive(), loadDefault()]);
    return started;
  }
  return { root, start, refresh() { if (select.value) loadSelected(); } };
}

export async function renderComparison(host, context) {
  const compare = createComparison(context, false);
  host.replaceChildren(heading('Compare audits', 'Compare scores and see which rules changed.'), compare.root);
  await compare.start();
}
