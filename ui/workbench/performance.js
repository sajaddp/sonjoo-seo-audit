import { api, el, table } from './core.js';
import { field, action, post, selectionRows } from './enrichment.js';
import { download } from './tools.js';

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
  const metric = el(
    'select',
    {},
    Object.entries(metrics).map(([v, [n]]) => new Option(n, v))
  );
  const selectionBox = el('select', { multiple: true, size: 6 });
  const list = el('div', { class: 'stack' });
  const graph = el('div', { class: 'stack' });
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
      const label = row.error
        ? 'Unavailable'
        : row.unavailableRequests
          ? 'Partial local run'
          : row.scope === 'origin'
            ? 'Origin fallback'
            : performanceBand(key, row.metrics?.[key]);
      if (!groups.has(label)) groups.set(label, []);
      groups.get(label).push(row);
    }
    const show = (rows) =>
      list.replaceChildren(
        table(
          ['Page', metrics[key][0], 'Scope', 'Time / version', 'Diagnostics'],
          rows.map((r) => [
            urlLink(r.url),
            r.metrics?.[key] ?? '—',
            r.scope || sources[r.source],
            (r.at || 'Unknown') + ' · ' + (r.version || 'Version unavailable'),
            r.error || el('details', {}, el('summary', {}, 'Evidence'), el('pre', {}, JSON.stringify(r, null, 2))),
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
          ' selected pages measured. Shares use all selected URLs. Lab timings are diagnostic. Field measurements use the 75th percentile.'
      ),
      table(
        [metrics[key][0], 'URLs', 'Share'],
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
      action('Export measurements', () =>
        download('performance.json', JSON.stringify({ metric: key, filters, records }, null, 2))
      )
    );
    show(records);
  }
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
    const hit = cache.find(
      (r) => r.source === kind && r.device === mode && r.url === url && Date.now() - r.cachedAt < 3600000
    );
    if (hit && !reload.checked) return hit;
    let data;
    if (kind === 'crux') {
      const d = await api('/api/crux', {
        method: 'POST',
        signal,
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ url, device: mode === 'mobile' ? 'PHONE' : 'DESKTOP', fallback: true }),
      });
      const [lcp, inp, cls] = (d.p75 ?? []).map((v) =>
        typeof v === 'string' && /^\d+(?:\.\d+)?$/.test(v) ? Number(v) : v
      );
      data = {
        scope: d.scope,
        address: d.address,
        period: d.period,
        at: new Date().toISOString(),
        version: 'CrUX v1',
        metrics: { 'largest-contentful-paint': lcp, 'interaction-to-next-paint': inp, 'cumulative-layout-shift': cls },
      };
    } else data = await post({ action: kind, audit: context.id, url, device: mode }, signal);
    const record = { ...data, url, device: mode, source: kind, cachedAt: Date.now() };
    cache = [record, ...cache.filter((r) => !(r.source === kind && r.device === mode && r.url === url))].slice(0, 50);
    persist();
    return record;
  }
  const cancel = action('Cancel measurements', () => controller?.abort());
  cancel.hidden = true;
  const run = action('Measure selected URLs', async () => {
    const targets = [...selectionBox.selectedOptions].map((o) => inventory[o.value]);
    if (!targets.length || targets.length > 5) {
      notice.textContent = 'Choose 1–5 URLs.';
      return;
    }
    controller = new AbortController();
    const { signal } = controller;
    records = [];
    draw();
    cancel.hidden = false;
    const controls = [run, source, device, selectionBox, reload, load, clear];
    controls.forEach((c) => (c.disabled = true));
    try {
      for (const row of targets) {
        notice.textContent = 'Measuring ' + (records.length + 1) + ' of ' + targets.length + '…';
        try {
          records.push(await measure(row, signal));
        } catch (e) {
          if (signal.aborted) break;
          records.push({
            url: row.url,
            source: source.value,
            device: device.value,
            error: e.message,
            at: new Date().toISOString(),
          });
        }
        draw();
      }
      notice.textContent =
        (signal.aborted ? 'Cancelled · ' : '') + records.length + ' results including unavailable observations.';
    } finally {
      controls.forEach((c) => (c.disabled = false));
      cancel.hidden = true;
      device.disabled = source.value === 'browser';
    }
  });
  const load = action('Load filtered URLs', async () => {
    load.disabled = true;
    try {
      const query = new URLSearchParams(selection());
      const data = await selectionRows(context.base + '/crawl', () => query);
      filters = [...query];
      inventory = data.rows;
      selectionBox.replaceChildren(...inventory.map((r, i) => new Option(r.url, i)));
      scope.textContent = inventory.length + ' of ' + data.total + ' URLs. Filter Pages to narrow the selection.';
      records = [];
      draw();
    } catch (e) {
      notice.textContent = e.message;
    } finally {
      load.disabled = false;
    }
  });
  metric.onchange = draw;
  source.onchange = device.onchange = () => {
    records = [];
    draw();
    device.disabled = source.value === 'browser';
    check.hidden = source.value !== 'local';
    help.textContent = {
      local:
        'Runs local Node.js, Lighthouse and Chromium. Only same-origin GET requests are allowed. Blocked requests can affect the measurements.',
      browser: 'Uses the saved crawl profile. No new request.',
      psi: 'Send full URLs to Google. Uses PageSpeed API quota. Remote Lighthouse only.',
      crux: 'Send URLs without queries to Google. Origin fallback is separate from page measurements.',
    }[source.value];
  };
  const check = action('Check local runner', async () => {
    try {
      const data = await post({ action: 'local-check' });
      notice.textContent = 'Local Lighthouse available · Node ' + data.runtime;
    } catch (e) {
      notice.textContent = e.message;
    }
  });
  source.onchange();
  const clear = action('Clear cached results', () => {
    cache = [];
    persist();
    records = [];
    draw();
  });
  const root = el(
    'details',
    { class: 'investigation-disclosure' },
    el('summary', {}, 'Performance lab and field data'),
    el(
      'div',
      { class: 'stack investigation-disclosure-body' },
      load,
      scope,
      field('Select up to five URLs', selectionBox),
      el('div', { class: 'row' }, field('Source', source), field('Device', device), field('Metric', metric)),
      help,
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
      records = [];
      draw();
      scope.textContent = '';
    }
  };
  return root;
}
