import { searchInsights } from './search-insights.js';
import { isolateLtr, language, translated, t } from './locale.js';
import { api, el, formatDate, reportHref, safeAddress, startAudit, table, urlDetailHref } from './core.js';

const field = (title, input) => el('div', { class: 'field' }, el('label', { class: 'label', for: input.id }, title), input);
const button = (text, onclick) => el('button', { class: 'button', type: 'button', onclick }, text);
const post = (body, path = '/api/search-console') => api(path, {
  method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
});

function inspection(property) {
  const crawl = el('select', { id: 'google-crawl', required: true }, new Option(t('Select a saved crawl'), ''));
  const suggestions = el('datalist', { id: 'google-urls' });
  const url = el('input', { id: 'google-url', type: 'url', list: suggestions.id, placeholder: 'https://example.com/page', required: true });
  const status = el('p', { role: 'status' });
  const more = button(t('Load older reports'), load);
  let offset = 0;
  async function load() {
    more.disabled = true;
    try {
      const rows = await api('/api/audits?status=completed&limit=50&offset=' + offset);
      for (const row of rows) {
        if (row.hasCrawlInventory) crawl.add(new Option(row.startUrl + ' · ' + formatDate(row.startedAt) + ' #' + row.auditId.split('-').at(-1), row.auditId));
      }
      offset += rows.length;
      more.hidden = rows.length < 50;
      status.textContent = crawl.length === 1 ? t('Choose a report with a saved crawl inventory.') : '';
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
      if (crawl.value === id) status.textContent = t('Suggestions unavailable. Paste an exact URL from this crawl.');
    }
  };
  const inspect = button(t('Inspect URL'), async () => {
    if (![property, crawl, url].every(input => input.reportValidity())) return;
    const href = reportHref(crawl.value);
    inspect.disabled = crawl.disabled = url.disabled = property.disabled = true;
    status.textContent = t('Looking up index status…');
    try {
      await post({ action: 'inspect', property: property.value, url: url.value }, '/api' + href + '/search-console');
      status.replaceChildren(el('a', { href: href + '#search-console' }, t('View inspection results')));
    } catch (error) { status.textContent = error.message; }
    finally { inspect.disabled = crawl.disabled = url.disabled = property.disabled = false; }
  });
  return el('details', { ontoggle: event => {
    if (event.target.open && !offset && !more.disabled) load();
  } }, el('summary', {}, t('Inspect a URL from a saved crawl')),
  el('div', { class: 'stack' },
    el('p', { class: 'muted' }, t('Check Google’s recorded index status. Google receives the full URL, including query parameters.')),
    field(t('Search Console property'), property), field(t('Saved crawl'), crawl), el('div', { class: 'row' }, more),
    field(t('Exact crawl URL to send to Google'), url), suggestions, el('div', { class: 'row' }, inspect, status)));
}

function connection(settings) {
  const file = el('input', { id: 'google-client', type: 'file', accept: '.json' });
  const authorize = el('a', { class: 'button primary', target: '_blank', rel: 'noopener noreferrer', hidden: true }, t('Sign in with Google'));
  const setup = el('div', { class: 'stack', hidden: true },
    el('p', {}, t('Choose the JSON file for your Google Cloud Desktop app. Sonjoo requests read-only access for up to one hour. '),
      el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-search-console',
        target: '_blank', rel: 'noopener noreferrer' }, t('How to set up Google access'))),
    field(t('Desktop app JSON'), file));
  const connect = button(t('Connect to Google'), () => { setup.hidden = false; connect.hidden = true; file.focus(); });
  connect.classList.add('primary');
  const refresh = button(t('Refresh status'));
  const disconnect = button(t('Disconnect and revoke access'), () => run({ action: 'disconnect' }));
  const status = el('p', { role: 'status', class: 'google-status' });
  const feedback = el('p', { role: 'alert' });
  const property = el('select', { id: 'google-property', required: true });
  const start = el('input', { id: 'google-start', type: 'date', required: true });
  const end = el('input', { id: 'google-end', type: 'date', required: true });
  const requestLimit = el('input', { id: 'google-request-limit', type: 'number', min: 1, max: 120, value: 20, required: true });
  const includeQueries = el('input', { type: 'checkbox', 'aria-describedby': 'google-query-note' });
  const devices = el('input', { type: 'checkbox' });
  const compare = el('input', { type: 'checkbox' });
  const earlier = el('input', { id: 'google-earlier-start', type: 'date' });
  const until = el('input', { id: 'google-earlier-end', type: 'date' });
  const period = el('div', { class: 'row', hidden: true },
    field(t('Earlier start'), earlier), field(t('Earlier end'), until));
  compare.onchange = () => { period.hidden = !compare.checked; };
  const options = el('div', { class: 'stack', hidden: true },
    el('label', { class: 'row' }, devices, t('Include CTR by device')),
    el('label', { class: 'row' }, compare, t('Compare with an earlier period')), period,
    el('small', { class: 'muted' }, t('Each extra breakdown uses additional Google quota.')));
  includeQueries.onchange = () => { options.hidden = !includeQueries.checked; };
  const day = daysAgo => new Date(Date.now() - daysAgo * 86400000).toISOString().slice(0, 10);
  start.value = day(30);
  end.value = day(1);
  const tools = el('div', { class: 'stack', hidden: true }, settings ? inspection(property) : [
    field(t('Search Console property'), property),
    el('div', { class: 'row' }, field(t('Start date'), start), field(t('End date'), end), field(t('Request limit per run'), requestLimit)),
    el('label', { class: 'row' }, includeQueries, t('Analyze queries and find competing pages')), options,
    el('small', { class: 'muted', id: 'google-query-note' }, t('Request up to 20,000 query and page pairs from Google. Search terms stay with this audit, including when saved locally.')),
    el('p', { class: 'muted' }, t('Google receives the property and dates in Pacific time. Sonjoo matches up to 20,000 top pages locally.')),
  ]);
  const panel = el('div', { class: 'stack google-connection' },
    status, setup, el('div', { class: 'row' }, connect, authorize, refresh, disconnect), feedback, tools);

  let pending = false;
  function update(data) {
    pending = data.pending || Boolean(data.authorizationUrl);
    connect.hidden = data.connected || pending;
    setup.hidden = true;
    disconnect.hidden = !data.connected && !pending;
    disconnect.textContent = pending ? t('Cancel connection') : t('Disconnect and revoke access');
    refresh.hidden = disconnect.hidden;
    refresh.textContent = data.connected ? t('Refresh properties') : t('Refresh status');
    refresh.onclick = () => run({ action: data.connected ? 'properties' : 'status' });
    if (data.authorizationUrl) authorize.href = data.authorizationUrl;
    if (!pending) authorize.removeAttribute('href');
    authorize.hidden = !authorize.hasAttribute('href');
    status.textContent = t('Status: ') + (data.connected ? t('Connected') : pending ? t('Waiting for Google') : t('Not connected'));
    status.dataset.connected = String(Boolean(data.connected));
    if (pending) status.textContent += t('. After signing in, return here and refresh the status.');
    const sites = data.properties ?? [];
    tools.hidden = !sites.length;
    const previous = property.value;
    property.replaceChildren(new Option(t('Select a property'), ''), ...sites.map(site => new Option(site, site)));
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
        feedback.textContent = t('No verified properties available for this account.');
      }
    } catch (error) {
      if (error.status === 401 || body.action === 'disconnect') update({});
      else if (body.action === 'status') status.textContent = t('Connection status unavailable');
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
    } catch { feedback.textContent = t('Choose a Desktop app OAuth JSON file up to 16 KiB.'); }
  };
  window.addEventListener('focus', () => {
    if (pending && panel.getClientRects().length) run({ action: 'status' });
  });
  update({});
  status.textContent = t('Checking connection…');
  run({ action: 'status' });
  return {
    panel, refresh: () => run({ action: 'status' }),
    input() {
      if (tools.hidden) throw new Error(t('Connect to Google and select a verified property, or choose another option.'));
      if (![property, start, end, requestLimit].every(input => input.reportValidity()) || start.value > end.value) {
        throw new Error(t('Select a property and a valid date range.'));
      }
      const request = { method: 'google', property: property.value, start: start.value, end: end.value };
      request.requestLimit = requestLimit.valueAsNumber;
      if (includeQueries.checked) {
        request.includeQueries = true;
        if (devices.checked) request.includeDevices = true;
        if (compare.checked) {
          if (!earlier.value || !until.value || earlier.value > until.value || until.value >= start.value) {
            throw new Error(t('Choose an earlier, non-overlapping comparison period.'));
          }
          request.compare = { start: earlier.value, end: until.value };
        }
      }
      return request;
    },
  };
}

export function searchConsoleSettings() {
  return el('section', { class: 'settings-google', 'aria-labelledby': 'google-title' },
    el('div', {}, el('h2', { id: 'google-title' }, 'Google Search Console'),
      el('p', {}, t('Connect for read-only access to search performance and URL inspection. You can also import Pages.csv when starting an audit.'))),
    connection(true).panel);
}

export function searchConsoleOptions() {
  const pages = el('input', { id: 'google-pages', type: 'file', accept: '.csv', 'aria-describedby': 'pages-help' });
  const csv = el('div', { class: 'stack', hidden: true },
    el('p', {}, t('In Search Console, open Performance → Search results. Choose your dates, then Export → Download CSV. Unzip the download and choose Pages.csv.')),
    field('Pages.csv', pages),
    el('small', { id: 'pages-help', class: 'muted' }, t('Use the English export, up to 10,000 rows and 1.5 MiB. No sign-in needed. The file stays on this computer.')));
  const google = el('div', { hidden: true });
  let account;
  const choices = el('div', { class: 'google-methods' }, [
    ['none', t('Without Search Console')], ['csv', t('Import CSV')], ['google', t('Connect Google Search Console')],
  ].map(([value, label]) => el('label', {}, el('input', { type: 'radio', name: 'google-method', value, checked: value === 'none' }), label)));
  const method = () => choices.querySelector(':checked').value;
  const summary = el('a', { href: '#audit-google' }, t('Off'));
  choices.onchange = () => {
    summary.textContent = { none: t('Off'), csv: t('CSV file'), google: t('Google account') }[method()];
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
      el('small', { class: 'muted' }, t('Optional. Add clicks and impressions from a Pages.csv file or your Google account.')), choices, csv, google),
    get field() { return method() === 'csv' ? pages : choices.querySelector(':checked'); },
    refresh: () => account?.refresh(),
    async input() {
      if (method() === 'none') return undefined;
      if (method() === 'google') return account.input();
      const file = pages.files[0];
      if (!file) throw new Error(t('Choose Pages.csv from your Search Console export.'));
      if (file.size > 1536 * 1024) throw new Error(t('Choose a file up to 1.5 MiB.'));
      try {
        return { method: 'csv', input: new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()) };
      } catch { throw new Error(t('Choose a readable UTF-8 Pages.csv file.')); }
    },
  };
}

function queryOverlap({ byQuery, titles, truncated }, count, percent) {
  const groups = Object.entries(byQuery).filter(([, pages]) => Object.keys(pages).length > 1);
  const urls = new Set(groups.flatMap(([, pages]) => Object.keys(pages)));
  const heading = t('Possible keyword cannibalization');
  const body = el('div', { class: 'stack google-performance', tabindex: -1 });
  const filter = el('input', { type: 'search', placeholder: t('Filter by query or URL'), 'aria-label': t('Filter by query or URL') });
  const panel = el('details', { class: 'google-overlap' },
    el('summary', {}, heading, ' (', count(groups.length), ')'),
    el('p', { class: 'muted' }, t('Several pages can appear for the same query. Compare their titles and intent before making changes. Google may omit queries.')),
    truncated && el('p', {}, t('Only the first 20,000 query and page pairs are included.')),
    filter, body);
  let page = '';
  let offset = 0;
  const labels = [t('Page'), t('Page title'), t('Clicks'), t('Impressions'), 'CTR', t('Avg. position')];

  function forPage(url) {
    if (!urls.has(url)) return null;
    const link = button(t('Shared queries'), () => {
      page = url;
      filter.value = '';
      panel.open = true;
      show();
      panel.scrollIntoView({ block: 'center' });
    });
    link.setAttribute('aria-label', t('Shared queries') + ' · ' + url);
    return link;
  }

  function show(query = '', start = 0, focus = true) {
    const term = filter.value.trim().toLowerCase();
    const entries = query
      ? Object.entries(byQuery[query]).sort((a, b) => b[1].impressions - a[1].impressions)
      : groups.filter(([name, pages]) => page ? Object.hasOwn(pages, page) :
        name.toLowerCase().includes(term) || Object.keys(pages).some(url => url.toLowerCase().includes(term)));
    const end = Math.min(start + 25, entries.length);
    const visible = entries.slice(start, end);
    filter.hidden = Boolean(page || query);
    body.replaceChildren();
    if (query) {
      const cells = visible.map(([url, row]) => [
        el('div', { class: 'google-page' }, el('bdi', {}, url), forPage(url)),
        el('bdi', {}, titles[url] || t('Title unavailable')),
        ...[count(row.clicks), count(row.impressions), percent(row.ctr), row.position.toFixed(2)]
          .map((value, i) => [el('span', { class: 'google-stat-label', 'aria-hidden': 'true' }, labels[i + 2]), value]),
      ]);
      body.append(el('div', { class: 'row' }, button(t('Back'), () => show('', offset)), el('strong', {}, el('bdi', {}, query))),
        table(labels, cells, { label: heading }));
    } else {
      offset = start;
      if (page) body.append(el('div', { class: 'row' },
        button(t('All shared queries'), () => { page = ''; show(); }), el('bdi', {}, page)));
      if (!entries.length) body.append(el('p', { role: 'status' }, t('No shared queries found in these results.')));
      for (const [name, pages] of visible) {
        body.append(el('button', { type: 'button', class: 'google-query', onclick: () => show(name) },
          el('bdi', {}, name), el('span', { class: 'muted' }, t('Pages'), ' · ', count(Object.keys(pages).length))));
      }
    }
    if (entries.length > 25) {
      const prev = button(t('Previous'), () => show(query, start - 25));
      const next = button(t('Next'), () => show(query, end));
      prev.disabled = !start;
      next.disabled = end === entries.length;
      body.append(el('div', { class: 'row' }, prev, (start + 1) + '–' + end + ' / ' + entries.length, next));
    }
    if (focus) body.focus();
  }
  filter.oninput = () => show('', 0, false);
  show('', 0, false);
  return { panel, forPage };
}

export function renderSearchConsole(host, { performance, inspection, error }, context) {
  const { result, retained } = context;
  host.append(el('h2', {}, 'Google Search Console'));
  if (error) host.append(el('p', { role: 'alert' }, error));
  if (performance) {
    const { rows, source, note } = performance;
    const matched = rows.filter(row => row[0] === 'matched');
    const total = column => matched.reduce((sum, row) => sum + Number(row[column]), 0);
    const clicks = total(6);
    const impressions = total(7);
    const measured = value => value != null && value !== '' && Number.isFinite(Number(value));
    const count = value => measured(value) ? Number(value).toLocaleString(language) : '—';
    const percent = value => Number(value).toLocaleString(language, { style: 'percent', maximumFractionDigits: 2 });
    const overlap = performance.queries && queryOverlap(performance.queries, count, percent);
    const metrics = [[t('Matched pages'), matched.length], [t('Clicks'), matched.length ? clicks : null],
      [t('Impressions'), matched.length ? impressions : null], ['CTR', impressions ? percent(clicks / impressions) : null]];
    const search = el('input', { type: 'search', placeholder: t('Filter by URL'), 'aria-label': t('Filter by URL') });
    const matches = new Map([['matched', 'In both'], ['unmatched', 'Search Console only'], ['missing', 'No Google match'], ['invalid', 'Invalid URL'], ['duplicate', 'Duplicate'], ['ambiguous', 'Ambiguous']]);
    const match = el('select', { 'aria-label': t('Filter by page match') }, new Option(t('All pages'), ''),
      [...matches].flatMap(([key, label]) => {
          const count = rows.filter(row => row[0] === key).length;
          return count ? [new Option(t(label) + ' (' + count.toLocaleString(language) + ')', key)] : [];
        }));
    const order = el('select', { 'aria-label': t('Sort pages by') }, new Option(t('Report order'), ''),
      new Option(t('Most impressions'), '7'), new Option(t('Most clicks'), '6'), new Option(t('Lowest CTR'), '8'),
      new Option(t('Best position'), '9'));
    const list = el('div', { class: 'stack google-performance' });
    const saved = history.state?.searchConsole;
    if (saved) {
      search.value = saved.query;
      match.value = saved.match;
      order.value = saved.order;
    }
    let offset = saved?.offset ?? 0;
    function remember() {
      if (location.hash === '#search-console' && host.isConnected) {
        history.replaceState({ searchConsole: { query: search.value, match: match.value, order: order.value, offset } }, '');
      }
    }
    window.addEventListener('hashchange', remember);
    const labels = [t('Page'), t('Match'), t('Clicks'), t('Impressions'), 'CTR', t('Avg. position')];
    let starting = false;
    function pageCell(status, url, page, httpStatus) {
      const target = url || page;
      if (status === 'invalid' || !safeAddress(target)) return target;
      const inventory = result.extras?.crawlIndex?.available;
      const issues = url && (inventory ? urlDetailHref(url, 'search-console') : !result.run?.crawl && '#fix-queue');
      const label = inventory && !httpStatus ? t('View details') : t('View issues');
      const message = el('span', { role: 'alert', class: 'google-audit-error' });
      const audit = button(t('Audit URL'), async () => {
        if (starting) return;
        starting = true;
        audit.disabled = true;
        message.textContent = '';
        audit.textContent = t('Starting…');
        try {
          const started = await startAudit(JSON.stringify({ url: target, crawl: false, save: !retained }));
          if (started) location.assign('/activity?' + new URLSearchParams({ run: started.runId, open: 'report' }));
          else queueMicrotask(() => audit.focus());
        } catch (error) {
          message.textContent = error.message;
          if (error.status === 409) message.append(' ', el('a', { href: '/activity' }, t('View activity')));
        } finally {
          starting = false;
          audit.disabled = false;
          audit.textContent = t('Audit URL');
        }
      });
      audit.setAttribute('aria-label', t('Audit URL') + ' ' + isolateLtr(target));
      return el('div', { class: 'google-page' }, el('bdi', {}, target),
        el('div', { class: 'google-actions' },
          issues && el('a', { href: issues, 'aria-label': t('{action} for {url}', { action: label, url: isolateLtr(target) }) }, label), overlap?.forPage(safeAddress(page || url)?.split('#')[0]), audit), message);
    }
    const clear = button(t('Clear filters'), () => {
      search.value = match.value = '';
      show();
      search.focus();
    });
    function show(start = 0) {
      clear.hidden = !search.value && !match.value;
      const query = search.value.trim().toLowerCase();
      const selected = rows.filter(row => (!match.value || match.value === row[0])
        && [row[1], row[5]].some(url => url.toLowerCase().includes(query)));
      offset = start = start < selected.length ? start : 0;
      remember();
      const sort = Number(order.value);
      if (sort) {
        const direction = sort < 8 ? -1 : 1;
        selected.sort((a, b) => measured(a[sort]) && measured(b[sort])
          ? direction * (Number(a[sort]) - Number(b[sort]))
          : Number(measured(b[sort])) - Number(measured(a[sort])));
      }
      const max = selected.reduce((peak, row) => Math.max(peak, Number(row[7]) || 0), 0);
      const end = Math.min(start + 50, selected.length);
      const cells = selected.slice(start, end).map(([status, url, httpStatus, , , page, clicks, impressions, ctr, position]) => {
        const volume = el('span', { class: 'google-volume' }, count(impressions),
          max > 0 && measured(impressions) && el('meter', { 'aria-hidden': 'true', max, value: impressions }));
        const values = [count(clicks), volume, measured(ctr) ? percent(ctr) : '—', measured(position) ? Number(position).toFixed(2) : '—'];
        return [pageCell(status, url, page, httpStatus), el('span', { class: 'google-match' }, translated ? t(matches.get(status) ?? status) : status), ...values.map((value, i) =>
          [el('span', { class: 'google-stat-label', 'aria-hidden': 'true' }, labels[i + 2]), value])];
      });
      const results = cells.length ? table(labels, cells, { label: t('Search performance by page') })
        : el('p', { role: 'status' }, t('No matching pages. Check the URL or choose a different match filter.'));
      list.replaceChildren(results);
      if (selected.length > 50) {
        const navigate = offset => {
          show(offset);
          list.querySelector('.table-scroll').focus();
        };
        const previous = button(t('Previous'), () => navigate(start - 50));
        const next = button(t('Next'), () => navigate(end));
        previous.disabled = !start;
        next.disabled = end === selected.length;
        list.append(el('div', { class: 'row' }, previous, t('{range} of {total}', { range: isolateLtr(count(start + 1) + '–' + count(end)), total: count(selected.length) }), next));
      }
    }
    order.onchange = match.onchange = search.oninput = () => show();
    host.append(el('div', { class: 'stack google-results' },
      el('p', { class: 'muted' }, source.endsWith(' · Imported') ? source + ' ' + performance.date + ' UTC' : source),
      el('h3', {}, t('Search performance for matched pages')),
      el('dl', { class: 'google-metrics' }, metrics.map(([name, value]) =>
        el('div', {}, el('dt', { class: 'muted' }, name), el('dd', {}, value?.toLocaleString(language) ?? '—')))),
      note && el('p', { class: 'muted' }, note),
      retained && rows.length > 0 && el('strong', {}, 'A new audit replaces this temporary report. Save it first to keep it.'),
      overlap?.panel,
      performance.queries && searchInsights(performance, context),
      rows.length > 1 && el('div', { class: 'row google-filters' }, search, match, order, clear),
      rows.length > 1 && el('small', { class: 'muted' }, t('Filters apply to the table. Bars compare impressions with the highest value in the selection.')),
      list));
    show(offset);
  }
  if (inspection) {
    const [row] = inspection.rows;
    host.append(el('div', { class: 'stack google-results' }, el('h3', {}, 'Latest URL inspection'),
      el('bdi', {}, row[1]), el('p', { class: 'muted' }, inspection.source),
      table(['Field', t('Result')], inspection.fields.map((name, i) => [name, row[6 + i]])),
      el('p', { class: 'muted' }, inspection.note)));
  }
}
