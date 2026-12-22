import { api, el, formatDate, reportHref, safeAddress, table, urlDetailHref } from './core.js';

const field = (title, input) => el('div', { class: 'field' }, el('label', { class: 'label', for: input.id }, title), input);
const button = (text, onclick) => el('button', { class: 'button', type: 'button', onclick }, text);
const post = (body, path = '/api/search-console') => api(path, {
  method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
});

function inspection(property) {
  const crawl = el('select', { id: 'google-crawl', required: true }, new Option('Select a saved crawl', ''));
  const suggestions = el('datalist', { id: 'google-urls' });
  const url = el('input', { id: 'google-url', type: 'url', list: suggestions.id, placeholder: 'https://example.com/page', required: true });
  const status = el('p', { role: 'status' });
  const more = button('Load older reports', load);
  let offset = 0;
  async function load() {
    more.disabled = true;
    try {
      const rows = await api('/api/audits?status=completed&limit=50&offset=' + offset);
      for (const row of rows) {
        if (row.hasCrawlInventory) crawl.add(new Option(row.startUrl + ' · ' + formatDate(row.startedAt), row.auditId));
      }
      offset += rows.length;
      more.hidden = rows.length < 50;
      status.textContent = crawl.length === 1 ? 'Choose a report with a saved crawl inventory.' : '';
    } catch (error) { status.textContent = error.message; }
    finally { more.disabled = false; }
  }
  crawl.onchange = async () => {
    const id = crawl.value;
    suggestions.replaceChildren();
    url.value = status.textContent = '';
    if (!id) return;
    try {
      const { rows } = await api('/api' + reportHref(id) + '/crawl?limit=100');
      if (crawl.value === id) suggestions.append(...rows.map(row => new Option('', row.url)));
    } catch {
      if (crawl.value === id) status.textContent = 'Suggestions unavailable. Paste an exact URL from this crawl.';
    }
  };
  const inspect = button('Inspect URL', async () => {
    if (![property, crawl, url].every(input => input.reportValidity())) return;
    const href = reportHref(crawl.value);
    inspect.disabled = true;
    status.textContent = 'Looking up index status…';
    try {
      await post({ action: 'inspect', property: property.value, url: url.value }, '/api' + href + '/search-console');
      status.replaceChildren(el('a', { href: href + '#search-console' }, 'View inspection results'));
    } catch (error) { status.textContent = error.message; }
    finally { inspect.disabled = false; }
  });
  return el('details', { ontoggle: event => {
    if (event.target.open && !offset && !more.disabled) load();
  } }, el('summary', {}, 'Inspect a URL from a saved crawl'),
  el('div', { class: 'stack' },
    el('p', { class: 'muted' }, 'Check Google’s recorded index status. Google receives the full URL, including query parameters.'),
    field('Search Console property', property), field('Saved crawl', crawl), el('div', { class: 'row' }, more),
    field('Exact crawl URL to send to Google', url), suggestions, el('div', { class: 'row' }, inspect, status)));
}

function connection(settings) {
  const file = el('input', { id: 'google-client', type: 'file', accept: '.json' });
  const authorize = el('a', { class: 'button primary', target: '_blank', rel: 'noopener noreferrer', hidden: true }, 'Sign in with Google');
  const setup = el('div', { class: 'stack', hidden: true },
    el('p', {}, 'Choose the JSON file for your Google Cloud Desktop app. Sonjoo requests read-only access for up to one hour. ',
      el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-search-console',
        target: '_blank', rel: 'noopener noreferrer' }, 'How to set up Google access')),
    field('Desktop app JSON', file));
  const connect = button('Connect to Google', () => { setup.hidden = false; connect.hidden = true; file.focus(); });
  connect.classList.add('primary');
  const refresh = button('Refresh status');
  const disconnect = button('Disconnect and revoke access', () => run({ action: 'disconnect' }));
  const status = el('p', { role: 'status', class: 'muted' });
  const feedback = el('p', { role: 'alert' });
  const property = el('select', { id: 'google-property', required: true });
  const start = el('input', { id: 'google-start', type: 'date', required: true });
  const end = el('input', { id: 'google-end', type: 'date', required: true });
  const day = daysAgo => new Date(Date.now() - daysAgo * 86400000).toISOString().slice(0, 10);
  start.value = day(30);
  end.value = day(1);
  const tools = el('div', { class: 'stack', hidden: true }, settings ? inspection(property) : [
    field('Search Console property', property),
    el('div', { class: 'row' }, field('Start date', start), field('End date', end)),
    el('p', { class: 'muted' }, 'Google receives the property and dates in Pacific time. Sonjoo matches up to 1,000 top pages locally.'),
  ]);
  const panel = el('div', { class: 'stack google-connection' }, setup,
    el('div', { class: 'row' }, connect, authorize, refresh, disconnect), status, feedback, tools);

  let pending = false;
  function update(data) {
    pending = data.pending || Boolean(data.authorizationUrl);
    connect.hidden = data.connected || pending;
    setup.hidden = true;
    disconnect.hidden = !data.connected && !pending;
    disconnect.textContent = pending ? 'Cancel connection' : 'Disconnect and revoke access';
    refresh.hidden = disconnect.hidden;
    refresh.textContent = data.connected ? 'Refresh properties' : 'Refresh status';
    refresh.onclick = () => run({ action: data.connected ? 'properties' : 'status' });
    if (data.authorizationUrl) authorize.href = data.authorizationUrl;
    if (!pending) authorize.removeAttribute('href');
    authorize.hidden = !authorize.hasAttribute('href');
    status.textContent = 'Status: ' + (data.connected ? 'Connected' : pending ? 'Waiting for Google' : 'Not connected');
    if (pending) status.textContent += '. After signing in, return here and refresh the status.';
    const sites = data.properties ?? [];
    tools.hidden = !sites.length;
    const previous = property.value;
    property.replaceChildren(new Option('Select a property', ''), ...sites.map(site => new Option(site, site)));
    if (sites.includes(previous)) property.value = previous;
    else if (sites.length === 1) property.value = sites[0];
  }

  async function run(body) {
    if (panel.inert) return;
    panel.inert = true;
    feedback.textContent = '';
    try {
      let data = await post(body);
      update(data);
      if (data.connected && !data.properties?.length && body.action === 'status') {
        data = await post({ action: 'properties' });
        update(data);
      }
      if (data.connected && !data.properties?.length) {
        feedback.textContent = 'No verified properties available for this account.';
      }
    } catch (error) {
      if (error.status === 401 || body.action === 'disconnect') update({});
      feedback.textContent = error.message;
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
    } catch { feedback.textContent = 'Choose a Desktop app OAuth JSON file up to 16 KiB.'; }
  };
  window.addEventListener('focus', () => {
    if (pending && panel.getClientRects().length) run({ action: 'status' });
  });
  update({});
  run({ action: 'status' });
  return {
    panel, refresh: () => run({ action: 'status' }),
    input() {
      if (tools.hidden) throw new Error('Connect to Google and select a verified property, or choose another option.');
      if (![property, start, end].every(input => input.reportValidity()) || start.value > end.value) {
        throw new Error('Select a property and a valid date range.');
      }
      return { method: 'google', property: property.value, start: start.value, end: end.value };
    },
  };
}

export function searchConsoleSettings() {
  return el('section', { class: 'panel stack settings-google', 'aria-labelledby': 'google-title' },
    el('h2', { id: 'google-title' }, 'Google Search Console'),
    el('p', { class: 'muted' }, 'Connect your Google account to include search performance data in your audits.'),
    connection(true).panel);
}

export function searchConsoleOptions() {
  const pages = el('input', { id: 'google-pages', type: 'file', accept: '.csv', 'aria-describedby': 'pages-help' });
  const csv = el('div', { class: 'stack', hidden: true },
    el('p', {}, 'In Search Console, open Performance → Search results. Choose your dates, then Export → Download CSV. Unzip the download and choose Pages.csv.'),
    field('Pages.csv', pages),
    el('small', { id: 'pages-help', class: 'muted' }, 'Use the English export, up to 1,000 rows and 1 MiB. No sign-in needed. The file stays on this computer.'));
  const google = el('div', { hidden: true });
  let account;
  const choices = el('div', { class: 'google-methods' }, [
    ['none', 'Without Search Console'], ['csv', 'Import CSV'], ['google', 'Connect Google Search Console'],
  ].map(([value, label]) => el('label', {}, el('input', { type: 'radio', name: 'google-method', value, checked: value === 'none' }), label)));
  const method = () => choices.querySelector(':checked').value;
  const summary = el('a', { href: '#audit-google' }, 'Off');
  choices.onchange = () => {
    summary.textContent = { none: 'Off', csv: 'CSV file', google: 'Google account' }[method()];
    csv.hidden = method() !== 'csv';
    google.hidden = method() !== 'google';
    if (!google.hidden) {
      if (account) account.refresh();
      else {
        account = connection(false);
        google.append(account.panel);
      }
    }
  };
  return {
    summary,
    panel: el('fieldset', { id: 'audit-google', tabindex: -1, class: 'run-google stack' }, el('legend', {}, 'Google Search Console'),
      el('small', { class: 'muted' }, 'Optional. Add clicks and impressions from a Pages.csv file or your Google account.'), choices, csv, google),
    get field() { return method() === 'csv' ? pages : choices.querySelector(':checked'); },
    refresh: () => account?.refresh(),
    async input() {
      if (method() === 'none') return undefined;
      if (method() === 'google') return account.input();
      const file = pages.files[0];
      if (!file) throw new Error('Choose Pages.csv from your Search Console export.');
      if (file.size > 1024 * 1024) throw new Error('Choose a file up to 1 MiB.');
      try {
        return { method: 'csv', input: new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()) };
      } catch { throw new Error('Choose a readable UTF-8 Pages.csv file.'); }
    },
  };
}

export function renderSearchConsole(host, { performance, inspection, error }, { result, retained }) {
  host.append(el('h2', {}, 'Google Search Console'));
  if (error) host.append(el('p', { role: 'alert' }, error));
  if (performance) {
    const { rows, source, note } = performance;
    const matched = rows.filter(row => row[0] === 'matched');
    const total = column => matched.reduce((sum, row) => sum + Number(row[column]), 0);
    const clicks = total(6);
    const impressions = total(7);
    const count = value => value ? Number(value).toLocaleString() : '—';
    const percent = value => Number(value).toLocaleString(undefined, { style: 'percent', maximumFractionDigits: 2 });
    const metrics = [['Matched pages', matched.length], ['Clicks', matched.length ? clicks : null],
      ['Impressions', matched.length ? impressions : null], ['CTR', impressions ? percent(clicks / impressions) : null]];
    const search = el('input', { type: 'search', placeholder: 'Filter by URL', 'aria-label': 'Filter by URL' });
    const match = el('select', { 'aria-label': 'Filter by page match' }, new Option('All pages', ''),
      [['matched', 'In both'], ['unmatched', 'Search Console only'], ['missing', 'No Google match'], ['invalid', 'Invalid URL']]
        .flatMap(([key, label]) => {
          const count = rows.filter(row => row[0] === key).length;
          return count ? [new Option(label + ' (' + count.toLocaleString() + ')', key)] : [];
        }));
    const list = el('div', { class: 'stack google-performance' });
    const labels = ['Page', 'Match', 'Clicks', 'Impressions', 'CTR', 'Avg. position'];
    let starting = false;
    function pageCell(status, url, page, httpStatus) {
      const target = url || page;
      if (status === 'invalid' || !safeAddress(target)) return target;
      const inventory = result.extras?.crawlIndex?.available;
      const issues = url && (inventory ? urlDetailHref(url, 'search-console') : !result.run?.crawl && '#fix-queue');
      const label = inventory && !httpStatus ? 'View details' : 'View issues';
      const message = el('span', { role: 'alert', class: 'google-audit-error' });
      const audit = button('Audit URL', async () => {
        if (starting) return;
        starting = true;
        audit.disabled = true;
        message.textContent = '';
        audit.textContent = 'Starting…';
        try {
          const { runId } = await post({ url: target, crawl: false, save: !retained }, '/api/runs');
          location.assign('/activity?' + new URLSearchParams({ run: runId, open: 'report' }));
        } catch (error) {
          starting = false;
          audit.disabled = false;
          audit.textContent = 'Audit URL';
          message.textContent = error.message;
          if (error.status === 409) message.append(' ', el('a', { href: '/activity' }, 'View activity'));
        }
      });
      audit.setAttribute('aria-label', 'Audit URL ' + target);
      return el('div', { class: 'google-page' }, el('bdi', {}, target),
        el('div', { class: 'google-actions' },
          issues && el('a', { href: issues, 'aria-label': label + ' for ' + target }, label), audit), message);
    }
    function show(start = 0) {
      const query = search.value.trim().toLowerCase();
      const selected = rows.filter(row => (!match.value || match.value === row[0])
        && [row[1], row[5]].some(url => url.toLowerCase().includes(query)));
      const end = Math.min(start + 50, selected.length);
      const cells = selected.slice(start, end).map(([status, url, httpStatus, , , page, clicks, impressions, ctr, position]) => {
        const values = [count(clicks), count(impressions), ctr ? percent(ctr) : '—', position ? Number(position).toFixed(2) : '—'];
        return [pageCell(status, url, page, httpStatus), status, ...values.map((value, i) =>
          [el('span', { class: 'google-stat-label', 'aria-hidden': 'true' }, labels[i + 2]), value])];
      });
      list.replaceChildren(cells.length ? table(labels, cells,
        { label: 'Search performance by page' }) : el('p', {}, 'No matching pages.'));
      if (selected.length > 50) {
        const previous = button('Previous', () => show(start - 50));
        const next = button('Next', () => show(end));
        previous.disabled = !start;
        next.disabled = end === selected.length;
        list.append(el('div', { class: 'row' }, previous, (start + 1) + '–' + end + ' of ' + selected.length, next));
      }
    }
    match.onchange = search.oninput = () => show();
    host.append(el('div', { class: 'panel stack google-results' },
      el('p', { class: 'muted' }, source.endsWith(' · Imported') ? source + ' ' + performance.date + ' UTC' : source),
      el('h3', {}, 'Search performance for matched pages'),
      el('dl', { class: 'google-metrics' }, metrics.map(([name, value]) =>
        el('div', {}, el('dt', { class: 'muted' }, name), el('dd', {}, value?.toLocaleString() ?? '—')))),
      el('p', { class: 'muted' }, note),
      rows.length > 0 && el('p', {}, 'View issues from this report or select Audit URL to run a new single-page audit.',
        retained && el('strong', {}, ' A new audit replaces this temporary report. Save it first to keep it.')),
      rows.length > 1 && el('div', { class: 'row' }, search, match), list));
    show();
  }
  if (inspection) {
    const [row] = inspection.rows;
    host.append(el('div', { class: 'panel stack google-results' }, el('h3', {}, 'Latest URL inspection'),
      el('p', {}, row[1]), el('p', { class: 'muted' }, inspection.source),
      table(['Field', 'Result'], inspection.fields.map((name, i) => [name, row[6 + i]])),
      el('p', { class: 'muted' }, inspection.note)));
  }
}
