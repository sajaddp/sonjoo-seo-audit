import { t } from './locale.js';
import { counted, el, table } from './core.js';
import { field, action, post, selectionRows } from './enrichment.js';
import { clearFieldCache, download, fieldAddress, fieldObservation } from './tools.js';

const metrics = {
  'largest-contentful-paint': ['LCP · ms', 2500, 4000],
  'cumulative-layout-shift': ['CLS · unitless', 0.1, 0.25],
  'interaction-to-next-paint': ['INP · ms', 200, 500],
  'first-contentful-paint': ['FCP · ms', 1800, 3000],
  'total-blocking-time': ['Total blocking time · ms'],
  'speed-index': ['Speed Index · ms'],
  'server-response-time': ['Server response · ms'],
};
export function performanceBand(key, value) {
  if (!Number.isFinite(value) || value < 0) return 'Missing';
  const [, low, high] = metrics[key];
  if (low == null) return value < 500 ? '<500 ms' : value < 2000 ? '500–<2000 ms' : '2000+ ms';
  return value <= low ? 'Good' : value <= high ? 'Needs improvement' : 'Poor';
}

export function performancePanel(context, selection, urlLink) {
  const sources = {
    local: 'Local Lighthouse',
    psi: 'PageSpeed Insights · Google lab',
    crux: 'CrUX · Google field p75',
    browser: 'Recorded Chromium · crawl',
  };
  const source = el(
    'select',
    {},
    Object.entries(sources).map(([v, n]) => new Option(n, v))
  );
  source.value = 'browser';
  const device = el('select', {}, new Option('Mobile', 'mobile'), new Option('Desktop', 'desktop'));
  const metric = el('select');
  const auditUrl = new URL(context.result.url ?? context.audit.startUrl);
  const selectionBox = el('select', { multiple: true, size: 6, class: 'measurement-urls' });
  const urlField = field('Select up to five URLs', selectionBox);
  const host = auditUrl.hostname.replace(/\.+$/, '');
  const publicDomain = host.includes('.') && !/(?:^|\.)(?:local|localhost|[0-9]+)$/.test(host);
  const list = el('div', { class: 'stack measurement-results' });
  const graph = el('div', { class: 'stack measurement-bands' });
  const notice = el('p', { role: 'status' });
  const help = el('p');
  const scope = el('p');
  const reload = el('input', { type: 'checkbox' });
  const storage = 'sonjoo.lab.' + context.id;
  let cache = [];
  try {
    const saved = JSON.parse(sessionStorage.getItem(storage));
    if (Array.isArray(saved)) cache = saved;
  } catch {
    /* Memory only. */
  }
  const persist = () => {
    try {
      sessionStorage.setItem(storage, JSON.stringify(cache));
    } catch {
      notice.textContent = 'Cache available in memory only.';
    }
  };
  let controller,
    records = [],
    inventory = [],
    filters = [];
  function draw() {
    list.replaceChildren();
    graph.replaceChildren();
    if (!records.length) return;
    const key = metric.value;
    const groups = new Map();
    const [label, good, poor] = metrics[key];
    for (const row of records) {
      const label = t(row.state) || (row.error
        ? t('Unavailable')
        : row.unavailableRequests
          ? 'Partial local run'
          : row.scope === 'origin'
            ? 'Origin fallback'
            : performanceBand(key, row.metrics?.[key]));
      if (!groups.has(label)) groups.set(label, []);
      groups.get(label).push(row);
    }
    const pageCell = (row) => {
      const address = row.address || row.final;
      if (!address || address === row.url) return urlLink(row.url);
      return el('div', {}, urlLink(row.url), el('p', {}, 'Measured at ', el('bdi', {}, address)));
    };
    const show = (rows) =>
      list.replaceChildren(
        table(
          [t('Page'), metrics[key][0], t('Scope'), 'Time / version', 'Diagnostics'],
          rows.map((r) => [
            pageCell(r),
            r.metrics?.[key] ?? '—',
            r.unavailableRequests ? 'Partial local run · ' + counted(r.unavailableRequests, 'unavailable request')
              : r.scope || sources[r.source],
            r.state ? '—' : (r.at || t('Unknown')) + ' · ' + (r.version || 'Version unavailable'),
            t(r.state) || r.error || el('details', {}, el('summary', {}, 'Evidence'), el('pre', {}, JSON.stringify(r, null, 2))),
          ]),
          { label: metrics[key][0] }
        )
      );
    const measured = records.filter(
      (r) => !r.error && !r.unavailableRequests && r.scope !== 'origin' && Number.isFinite(r.metrics?.[key])
    ).length;
    graph.append(
      el('strong', {}, sources[records[0].source] + ' · ' + records[0].device),
      el(
        'p',
        {},
        good == null
          ? 'Illustrative ranges in milliseconds'
          : label + ' · Good ≤ ' + good + ' · Needs improvement ≤ ' + poor + ' · Poor > ' + poor + ' (web.dev)'
      ),
      el(
        'p',
        {},
        measured +
          ' of ' +
          records.length +
          (records[0].source === 'crux'
            ? ' distinct page addresses measured. Query variants count once. Origin data is excluded from page results.'
            : ' selected pages measured. Shares use all selected URLs. Lab timings are diagnostic.')
      ),
      table(
        [metrics[key][0], t('URLs'), 'Share'],
        [...groups].map(([label, rows]) => [
          action(label, () => show(rows)),
          rows.length,
          el(
            'div',
            { class: 'row' },
            el('meter', { min: 0, max: records.length, value: rows.length, 'aria-label': label }),
            ((100 * rows.length) / records.length).toFixed(1) + '%'
          ),
        ]),
        { label: 'Performance bands' }
      ),
      ...(groups.size > 1 ? [action('Show all results', () => show(records))] : []),
      action('Export measurements', () =>
        download('performance.json', JSON.stringify({ metric: key, filters, records }, null, 2))
      )
    );
    show(records);
  }
  const cached = url => !reload.checked && cache.find(r =>
    r.source === source.value && r.device === device.value && r.url === url && Date.now() - r.cachedAt < 3600000);
  async function measure(row, signal) {
    const url = row.url,
      kind = source.value,
      mode = device.value;
    if (kind === 'browser')
      return {
        source: kind,
        url,
        device: 'Recorded profile',
        version: context.audit?.engineVersion,
        at: context.result.timestamp,
        metrics: {
          'largest-contentful-paint': row.lcpMs,
          'cumulative-layout-shift': row.cls,
          'interaction-to-next-paint': row.inpMs,
        },
      };
    if (kind === 'crux') {
      const { data: d, time } = await fieldObservation(url, mode === 'mobile' ? 'PHONE' : 'DESKTOP', true,
        { signal, refresh: reload.checked });
      const [lcp, inp, cls] = (d.p75 ?? []).map((v) =>
        typeof v === 'string' && /^\d+(?:\.\d+)?$/.test(v) ? Number(v) : v
      );
      return {
        url, device: mode, source: kind,
        scope: d.scope,
        address: d.address,
        period: d.period,
        at: new Date(time).toISOString(),
        version: 'CrUX v1',
        metrics: { 'largest-contentful-paint': lcp, 'interaction-to-next-paint': inp, 'cumulative-layout-shift': cls },
      };
    }
    const hit = cached(url);
    if (hit) return hit;
    const data = await post({ action: kind, audit: context.id, url, device: mode }, signal);
    const record = { ...data, url, device: mode, source: kind, cachedAt: Date.now() };
    cache = [record, ...cache.filter((r) => !(r.source === kind && r.device === mode && r.url === url))].slice(0, 50);
    persist();
    return record;
  }
  const cancel = action('Cancel measurements', () => controller?.abort());
  cancel.hidden = true;
  const run = action('Measure selected URLs', async () => {
    const selected = [...selectionBox.selectedOptions].map((o) => inventory[o.value]);
    const psi = source.value === 'psi';
    const limit = psi ? 50 : 5;
    if (!selected.length || selected.length > limit) {
      notice.textContent = 'Choose 1–' + limit + ' URLs.';
      return;
    }
    const reuse = new Map();
    if (psi) {
      for (const row of selected) {
        const hit = cached(row.url);
        if (hit) reuse.set(row.url, hit);
      }
      const requests = selected.length - reuse.size;
      if (requests && !confirm('Send ' + requests + ' full URLs to Google PageSpeed Insights (' +
        device.value + ')? ' + requests + ' requests · ' + reuse.size + ' cached.')) return;
    }
    let paused = false;
    const targets = source.value === 'crux'
      ? [...new Map(selected.map(row => [fieldAddress(row.url), row])).values()]
      : selected;
    runnerCheck?.abort();
    controller = new AbortController();
    const { signal } = controller;
    const batch = targets.map(({url}) => ({
      url, source: source.value, device: source.value === 'browser' ? 'Recorded profile' : device.value, state: 'Pending'
    }));
    records = batch;
    draw();
    cancel.hidden = false;
    const controls = [run, source, device, selectionBox, reload, load, clear, check];
    controls.forEach((c) => (c.disabled = true));
    try {
      for (const [index, row] of targets.entries()) {
        if (!root.isConnected || signal.aborted) break;
        notice.textContent = 'Measuring ' + (index + 1) + ' of ' + targets.length + '…';
        try {
          const measurement = reuse.get(row.url) ?? await measure(row, signal);
          if (signal.aborted) break;
          batch[index] = measurement;
        } catch (e) {
          if (signal.aborted) break;
          batch[index] = {url: row.url, source: source.value, device: device.value, error: e.message, at: new Date().toISOString()};
          if (psi && e.status === 429) { paused = true; break; }
        }
        draw();
      }
      if (records !== batch) return;
      for (const row of batch) if (row.state === 'Pending') row.state = paused ? 'Paused' : 'Cancelled';
      if (psi && (paused || signal.aborted)) reload.checked = false;
      notice.textContent = paused ? 'Quota reached. Retry later to resume using cached results.' : signal.aborted ? 'Cancelled. Completed results are still available.' : 'Measurements finished.';
      draw();
    } finally {
      controls.forEach((c) => (c.disabled = false));
      cancel.hidden = true;
      device.disabled = source.value === 'browser';
      run.disabled = !selectionBox.selectedOptions.length;
    }
  });
  function resetResults() {
    runnerCheck?.abort();
    records = [];
    notice.textContent = '';
    run.disabled = !selectionBox.selectedOptions.length;
    draw();
  }
  function updateEligibility() {
    const kind = source.value;
    for (const option of selectionBox.options) {
      const row = inventory[option.value];
      option.disabled = ((kind === 'psi' || kind === 'local') && row.measurement !== 'measured')
        || (kind === 'local' && (!publicDomain || new URL(row.url).origin !== auditUrl.origin));
      if (option.disabled) option.selected = false;
    }
    resetResults();
  }
  const load = action('Load filtered URLs', async () => {
    controller = new AbortController();
    const { signal } = controller;
    selectionBox.replaceChildren();
    resetResults();
    load.disabled = true;
    scope.textContent = 'Loading URLs…';
    try {
      const query = new URLSearchParams(selection());
      const data = await selectionRows(context.base + '/crawl', () => query, 1000, signal);
      if (signal.aborted) return;
      filters = [...query];
      inventory = data.rows;
      selectionBox.replaceChildren(...inventory.map((r, i) => new Option(r.url, i)));
      scope.textContent = inventory.length + ' of ' + data.total + ' URLs. Filter Pages to narrow the selection.';
      updateEligibility();
    } catch (e) {
      if (signal.aborted) return;
      scope.textContent = '';
      notice.textContent = e.message;
    } finally {
      load.disabled = false;
    }
  });
  metric.onchange = draw;
  selectionBox.onchange = device.onchange = resetResults;
  source.onchange = () => {
    const previous = metric.value;
    const lab = source.value === 'psi' || source.value === 'local';
    const names = lab ? Object.keys(metrics).filter(key => key !== 'interaction-to-next-paint')
      : ['largest-contentful-paint', 'cumulative-layout-shift', 'interaction-to-next-paint'];
    metric.replaceChildren(...names.map(key => new Option(metrics[key][0], key)));
    if (names.includes(previous)) metric.value = previous;
    urlField.firstChild.textContent = source.value === 'psi' ? 'Select up to 50 URLs' : 'Select up to five URLs';
    updateEligibility();
    device.disabled = source.value === 'browser';
    check.hidden = setup.hidden = source.value !== 'local';
    help.textContent = {
      local: publicDomain
        ? 'Choose measured pages on the audit origin. Only same-origin GET requests are allowed. Blocked requests can affect the measurements.'
        : 'Local Lighthouse requires a saved crawl of a public domain. Localhost and IP addresses are unavailable.',
      browser: 'Uses the saved crawl profile. No new request.',
      psi: 'Send full URLs of measured pages to Google. Uses PageSpeed API quota. Remote Lighthouse only.',
      crux: 'Send URLs without queries to Google. Query variants count once. Origin fallback is separate from page measurements.',
    }[source.value];
  };
  const setup = el('details', {}, el('summary', {}, 'Set up Local Lighthouse'),
    el('p', {}, 'Install Chromium or Chrome and Node.js 24. Install lighthouse@13 and puppeteer-core@26 in a trusted folder. Set SONJOO_LIGHTHOUSE_ROOT to its absolute path and restart Sonjoo. No API key is needed.'),
    el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/api/evidence-and-exports/#local-lighthouse',
      target: '_blank', rel: 'noopener noreferrer' }, 'Installation commands'));
  let runnerCheck;
  const check = action('Check local runner', async () => {
    runnerCheck = new AbortController();
    const { signal } = runnerCheck;
    check.disabled = true;
    notice.textContent = 'Checking local runner…';
    try {
      const data = await post({ action: 'local-check' }, signal);
      if (!signal.aborted) notice.textContent = 'Local Lighthouse available · Node ' + data.runtime;
    } catch (e) {
      if (!signal.aborted) {
        notice.textContent = e.message;
        setup.open = true;
      }
    } finally {
      check.disabled = !cancel.hidden;
    }
  });
  source.onchange();
  const clear = action('Clear cached results', () => {
    cache = [];
    clearFieldCache();
    persist();
    resetResults();
    notice.textContent = 'Cached results cleared.';
  });
  const root = el(
    'details',
    { class: 'investigation-disclosure' },
    el('summary', {}, t('Performance lab and field data')),
    el(
      'div',
      { class: 'stack investigation-disclosure-body' },
      load,
      scope,
      urlField,
      el('div', { class: 'row' }, field(t('Source'), source), field('Device', device), field('Metric', metric)),
      help, setup,
      el('label', {}, reload, ' Refresh results cached for one hour in this tab'),
      el('div', { class: 'row' }, check, run, cancel, clear),
      notice,
      graph,
      list
    )
  );
  root.ontoggle = () => {
    if (!root.open) {
      controller?.abort();
      selectionBox.replaceChildren();
      inventory = [];
      resetResults();
      scope.textContent = '';
    }
  };
  return root;
}
