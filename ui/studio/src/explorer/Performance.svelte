<script>
  import { onDestroy, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { counted } from '../../../workbench/core.js';
  import { post, selectionRows } from '../../../workbench/enrichment.js';
  import { clearFieldCache, download, fieldAddress, fieldObservation } from '../../../workbench/tools.js';
  import Icon from '../Icon.svelte';
  import { measurementValue, quantity, share, thresholds } from './coverage.js';
  import Bands from './Bands.svelte';
  import { performanceMeasures, metrics, recordedBand, performanceRanges } from '../../../workbench/performance.js';
  import DataTable from '../start/DataTable.svelte';
  import InventoryLink from './InventoryLink.svelte';

  let { context, selection } = $props();
  const sources = {
    local: 'Local Lighthouse', psi: 'PageSpeed Insights · Google lab',
    crux: 'CrUX · Google field p75', browser: 'Recorded Chromium · crawl',
  };
  const auditUrl = untrack(() => new URL(context.result.url ?? context.audit.startUrl));
  const host = auditUrl.hostname.replace(/\.+$/, '');
  const publicDomain = host.includes('.') && !/(?:^|\.)(?:local|localhost|[0-9]+)$/.test(host);
  const help = {
    local: publicDomain
      ? 'Choose measured pages on the audit origin. Only same-origin GET requests are allowed. Blocked requests can affect the measurements.'
      : 'Local Lighthouse requires a saved crawl of a public domain. Localhost and IP addresses are unavailable.',
    browser: 'Uses the saved crawl profile. No new request.',
    psi: 'Send full URLs of measured pages to Google. Uses PageSpeed API quota. Remote Lighthouse only.',
    crux: 'Send URLs without queries to Google. Query variants count once. Origin fallback is separate from page measurements.',
  };
  const storage = untrack(() => 'sonjoo.lab.' + context.id);
  let overview = $state(false);
  let recent = $state.raw([]);
  let cache = $state.raw([]);
  try {
    const saved = JSON.parse(sessionStorage.getItem(storage));
    if (Array.isArray(saved)) cache = saved.slice(0, 50);
  } catch { /* Memory only. */ }

  let source = $state('browser');
  let device = $state('mobile');
  let metric = $state('largest-contentful-paint');
  let lab = $derived(source === 'local' || source === 'psi');
  let names = $derived(lab ? Object.keys(metrics).filter(key => key !== 'interaction-to-next-paint')
    : ['largest-contentful-paint', 'cumulative-layout-shift', 'interaction-to-next-paint']);
  let selected = $state.raw([]);
  let reload = $state(false);
  let setup = $state(false);
  let notice = $state('');
  let scope = $state('');
  let controller, root;
  let checking = $state.raw(null);
  let loading = $state(false);
  let running = $state(false);
  let filters = [];
  let inventory = $state.raw([]);
  let records = $state.raw([]);
  let band = $state(null);
  function resultBand(row) {
    return row.state || (row.error ? 'Unavailable' : row.unavailableRequests ? 'Partial local run'
      : row.scope === 'origin' ? 'Origin fallback' : recordedBand(metric, row.metrics?.[metric], row.syntheticInpMs));
  }
  let groups = $derived.by(() => {
    const map = new Map();
    for (const row of records) {
      const label = resultBand(row);
      if (!map.has(label)) map.set(label, []);
      map.get(label).push(row);
    }
    return map;
  });
  const ranges = $derived(performanceRanges(metric));
  const measured = $derived(ranges.reduce((n, name) => n + (groups.get(name)?.length ?? 0), 0));

  onDestroy(() => { controller?.abort(); checking?.abort(); });

  function persist() {
    try { sessionStorage.setItem(storage, JSON.stringify(cache)); }
    catch { notice = t('Cache available in memory only.'); }
  }

  function cached(url) {
    return !reload && cache.find(r => r.source === source && r.device === device && r.url === url && Date.now() - r.cachedAt < 3600000);
  }

  async function measure(row, signal) {
    const { url } = row;
    if (source === 'browser') return {
      source, url, device: 'Recorded profile', version: context.audit?.engineVersion, at: context.result.timestamp,
      state: row.measurement === 'fetch-failed' || row.domChanges === 'Failed' ? 'Failed' : undefined,
      syntheticInpMs: row.syntheticInpMs,
      metrics: { 'largest-contentful-paint': row.lcpMs, 'cumulative-layout-shift': row.cls, 'interaction-to-next-paint': row.inpMs },
    };
    if (source === 'crux') {
      const { data, time } = await fieldObservation(url, device === 'mobile' ? 'PHONE' : 'DESKTOP', true, { signal, refresh: reload });
      const [lcp, inp, cls] = (data.p75 ?? []).map(v => typeof v === 'string' && /^\d+(?:\.\d+)?$/.test(v) ? Number(v) : v);
      return {
        url, device, source, scope: data.scope, address: data.address, period: data.period,
        at: new Date(time).toISOString(), version: 'CrUX v1',
        metrics: { 'largest-contentful-paint': lcp, 'interaction-to-next-paint': inp, 'cumulative-layout-shift': cls },
      };
    }
    const hit = cached(url);
    if (hit) return hit;
    const data = await post({ action: source, audit: context.id, url, device }, signal);
    signal.throwIfAborted();
    const record = { ...data, url, device, source, cachedAt: Date.now() };
    cache = [record, ...cache.filter(r => !(r.source === source && r.device === device && r.url === url))].slice(0, 50);
    persist();
    return record;
  }

  async function run() {
    if (running) return;
    const rows = selected.map(index => inventory[index]);
    const psi = source === 'psi';
    const limit = psi ? 50 : 5;
    if (!rows.length || rows.length > limit) {
      notice = t('Choose 1–{limit} URLs.', { limit });
      return;
    }
    const reuse = new Map();
    if (psi) {
      for (const row of rows) {
        const hit = cached(row.url);
        if (hit) reuse.set(row.url, hit);
      }
      const requests = rows.length - reuse.size;
      if (requests && !confirm(t('Send {requests} full URLs to Google PageSpeed Insights ({device})? {requests} requests · {cached} cached.',
        { requests, device, cached: reuse.size }))) return;
    }
    const targets = source === 'crux' ? [...new Map(rows.map(row => [fieldAddress(row.url), row])).values()] : rows;
    reset();
    const task = controller = new AbortController();
    const { signal } = task;
    running = true;
    let paused = false;
    const batch = targets.map(({ url }) => ({ url, source, device: source === 'browser' ? 'Recorded profile' : device, state: 'Pending' }));
    records = batch.slice();
    try {
      for (const [index, row] of targets.entries()) {
        if (!root?.isConnected || signal.aborted) break;
        notice = t('Measuring {index} of {total}…', { index: index + 1, total: targets.length });
        try {
          const measurement = reuse.get(row.url) ?? await measure(row, signal);
          if (signal.aborted) break;
          batch[index] = measurement;
        } catch (error) {
          if (signal.aborted) break;
          batch[index] = { url: row.url, source, device, error: error.message, at: new Date().toISOString() };
          if (psi && error.status === 429) paused = true;
        }
        if (source !== 'browser') {
          recent = [batch[index], ...recent.filter(r => r.url !== row.url || r.device !== device || r.source !== source)].slice(0, 100);
        }
        if (paused) break;
        records = batch.slice();
      }
      if (controller !== task) return;
      records = batch.map(row => row.state === 'Pending' ? { ...row, state: paused ? 'Paused' : 'Cancelled' } : row);
      if (psi && (paused || signal.aborted)) reload = false;
      notice = t(paused ? 'Quota reached. Retry later to resume using cached results.' : signal.aborted
        ? 'Cancelled. Completed results are still available.' : 'Measurements finished.');
    } finally { if (controller === task) running = false; }
  }

  function reset() {
    overview = false;
    checking?.abort();
    checking = null;
    records = [];
    band = null;
    notice = '';
  }

  function eligible(row) {
    if (lab && row.measurement !== 'measured') return false;
    return source !== 'local' || (publicDomain && URL.parse(row.url)?.origin === auditUrl.origin);
  }

  function changeSource(event) {
    source = event.currentTarget.value;
    if (!names.includes(metric)) metric = names[0];
    selected = selected.filter(index => eligible(inventory[index]));
    reset();
  }

  async function load() {
    const task = controller = new AbortController();
    selected = inventory = [];
    reset();
    loading = true;
    scope = t('Loading URLs…');
    try {
      const query = new URLSearchParams(selection());
      const data = await selectionRows(context.base + '/crawl', () => query, 1000, task.signal);
      if (task.signal.aborted) return;
      filters = [...query];
      inventory = data.rows;
      scope = t('{count} of {total} URLs. Filter Pages to narrow the selection.', { count: quantity(inventory.length), total: quantity(data.total) });
    } catch (failure) {
      if (task.signal.aborted) return;
      scope = '';
      notice = failure.message;
    } finally { if (controller === task) loading = false; }
  }

  async function check() {
    const task = checking = new AbortController();
    notice = t('Checking local runner…');
    try {
      const data = await post({ action: 'local-check' }, task.signal);
      if (!task.signal.aborted) notice = t('Local Lighthouse available · Node {version}', { version: data.runtime });
    } catch (error) {
      if (task.signal.aborted) return;
      notice = error.message;
      setup = true;
    } finally { if (checking === task) checking = null; }
  }

  function clear() {
    recent = [];
    cache = [];
    clearFieldCache();
    reset();
    notice = t('Cached results cleared.');
    persist();
  }

  export function showOverview() {
    if (!running) overview = true;
    return root;
  }

  export function close() {
    controller?.abort();
    controller = null;
    loading = running = false;
    selected = inventory = [];
    scope = '';
    reset();
    root.open = false;
  }
</script>

<details class="investigation-disclosure" bind:this={root} ontoggle={event => { if (!event.currentTarget.open) close(); }}>
  <summary><span>{t('Performance lab and field data')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="stack investigation-disclosure-body">
    <div class="row">
      <label class="field">{t('Source')}
        <select value={source} onchange={changeSource} disabled={running}>
          {#each Object.entries(sources) as [value, label]}<option {value}>{t(label)}</option>{/each}
        </select>
      </label>
      {#if source !== 'browser'}
      <label class="field">{t('Device')}
        <select bind:value={device} onchange={reset} disabled={running}>
          <option value="mobile">{t('Mobile')}</option><option value="desktop">{t('Desktop')}</option>
        </select>
      </label>
      {/if}
      <button type="button" disabled={running} onclick={() => overview = !overview} aria-expanded={overview}>{t('Performance overview')}</button>
    </div>
    {#if overview}
      <p class="muted">{t('All filtered URLs. Uses recorded data and recent results in this tab only. No new tests.')}</p>
      <Bands endpoint={context.base + '/crawl'} {selection} label={t(sources[source]) + ' · ' + t(source === 'browser' ? 'Recorded profile' : device === 'mobile' ? 'Mobile' : 'Desktop')}
        measures={performanceMeasures(source, device, [...recent, ...cache])}/>
    {/if}
    <hr/>
    <div class="row">
      <button type="button" disabled={running || loading} onclick={load}>{t('Load filtered URLs')}</button>
      {#if inventory.length}
        <label class="field">{t('Metric')}
          <select bind:value={metric} onchange={() => band = null}>
            {#each names as key}<option value={key}>{t(metrics[key][0])}</option>{/each}
          </select>
        </label>
      {/if}
    </div>
    {#if scope}<p role="status">{scope}</p>{/if}
    {#if inventory.length}
      <label class="field">{t(source === 'psi' ? 'Select up to 50 URLs' : 'Select up to five URLs')}
        <select multiple size="6" class="measurement-urls" bind:value={selected} disabled={running} onchange={reset}>
          {#each inventory as row, index}
            <option value={index} disabled={!eligible(row)} dir="ltr">{row.url}</option>
          {/each}
        </select>
      </label>
    {/if}
    <p>{t(help[source])}</p>
    <details hidden={source !== 'local'} bind:open={setup}>
      <summary>{t('Set up Local Lighthouse')}</summary>
      <p>{t('Install Chromium or Chrome and Node.js 24. Install lighthouse@13 and puppeteer-core@26 in a trusted folder. Set SONJOO_LIGHTHOUSE_ROOT to its absolute path and restart Sonjoo. No API key is needed.')}</p>
      <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/api/evidence-and-exports/#local-lighthouse" target="_blank" rel="noopener noreferrer">{t('Installation commands')}</a>
    </details>
    <label hidden={source === 'browser'}><input type="checkbox" bind:checked={reload} disabled={running}/> {t('Refresh results cached for one hour in this tab')}</label>
    <div class="row">
      <button type="button" hidden={source !== 'local'} disabled={running || !!checking} onclick={check}>{t('Check local runner')}</button>
      {#if inventory.length}
        <button type="button" disabled={running || !selected.length} onclick={run}>{t(source === 'browser' ? 'Show recorded results' : 'Measure selected URLs')}</button>
      {/if}
      <button type="button" hidden={!running} onclick={() => controller.abort()}>{t('Cancel measurements')}</button>
      <button type="button" hidden={source === 'browser'} disabled={running} onclick={clear}>{t('Clear cached results')}</button>
    </div>
    <p role="status">{notice}</p>
    {#if records.length}
      {const [label, good, poor] = $derived(metrics[metric])}
      <div class="stack measurement-bands">
        <strong>{t(sources[source])} · {t(records[0].device)}</strong>
        {#if measured}
          <p>{good == null ? t('Illustrative ranges in milliseconds') :
          t(label) + ' · ' + thresholds(good, poor) + ' (web.dev)'}</p>
        {:else if metric === 'interaction-to-next-paint' && (groups.has('Missing') || groups.has('Synthetic interaction'))}
          <p>{t('INP requires user interactions. Synthetic tests do not count as real interactions.')}</p>
        {/if}
        <p>{t(source === 'crux' ? '{measured} of {count} distinct page addresses measured. Query variants count once. Origin data is excluded from page results.'
          : 'Pages measured ({measured}/{count}). Shares use all selected URLs. Lab timings are diagnostic.', { measured: quantity(measured), count: quantity(records.length) })}</p>
        <DataTable label={t('Performance bands')} headers={[label, 'URLs', 'Share']}>
          {#each [...groups] as [name, rows] (name)}
            <tr>
              <td><button type="button" aria-pressed={band === name} onclick={() => band = band === name ? null : name}>{t(name)}</button></td><td>{quantity(rows.length)}</td>
              <td><bdi dir="ltr">{share(rows.length, records.length)}</bdi>{#if ranges.includes(name)}<progress aria-hidden="true" max={records.length} value={rows.length}></progress>{/if}</td>
            </tr>
          {/each}
        </DataTable>
        {#if groups.size > 1}<button type="button" onclick={() => band = null}>{t('Show all results')}</button>{/if}
        <button type="button" onclick={() => download('performance.json', JSON.stringify({ metric, filters, records }, null, 2))}>{t('Export measurements')}</button>
      </div>
      <div class="stack measurement-results">
        <DataTable label={t(label)} headers={['Page', label, 'Scope', 'Time / version', 'Diagnostics']}>
          {#each groups.get(band) ?? records as row}
            {const address = $derived(row.address || row.final)}
            {const state = $derived(resultBand(row))}
            {const value = $derived(state === 'Synthetic interaction' ? row.syntheticInpMs : row.metrics?.[metric])}
            <tr>
              <td><InventoryLink url={row.url} topic="performance"
                reason={[t(sources[row.source]), row.device && t(row.device), t(label), measurementValue(value), t(state)].filter(Boolean).join(' · ')}/>{#if address && address !== row.url}<p>{t('Measured at ')}<bdi>{address}</bdi></p>{/if}</td>
              <td>{measurementValue(value)}{#if state === 'Synthetic interaction'}{' · '}{t(state)}{/if}</td>
              <td>{row.unavailableRequests ? t('Partial local run') + ' · ' + counted(row.unavailableRequests, 'unavailable request') : row.scope || t(sources[row.source])}</td>
              <td>{row.state ? '—' : (row.at || t('Unknown')) + ' · ' + (row.version || t('Version unavailable'))}</td>
              <td>{#if row.state || row.error}{t(row.state) || row.error}
                {:else}<details><summary>{t('Evidence')}</summary><pre>{JSON.stringify(row, null, 2)}</pre></details>{/if}</td>
            </tr>
          {/each}
        </DataTable>
      </div>
    {/if}
  </div>
</details>
