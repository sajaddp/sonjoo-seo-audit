<script>
  import { api } from '../../../workbench/core.js';
  import { selectionRows } from '../../../workbench/enrichment.js';
  import { t } from '../../../workbench/locale.js';
  import { download } from '../../../workbench/tools.js';
  import DataTable from './DataTable.svelte';

  let { base, selection } = $props();
  const post = (path, body) => api(path, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
  const headers = ['URL', 'Lookup', 'Google verdict', 'Coverage', 'Indexing state', 'Google-selected canonical', 'Last Google crawl', 'Lookup time (UTC)'];
  const cells = row => [row.url, row.state, ...(row.values ?? Array(6).fill(''))];
  let sites = $state.raw(null);
  let site = $state('');
  let feedback = $state('');
  let status = $state('');
  let busy = $state(false);
  let running = $state(false);
  let resume = $state(false);
  let stopped = $state(false);
  let records = $state([]);
  let counts = $state.raw(null);
  let budget = $state(10);
  let input = $state();
  let revision = 0;
  const pending = $derived(records.filter(row => row.state === 'Pending'));
  const next = $derived(new Set(pending.slice(0, Number.isInteger(budget) && budget > 0 && budget <= 100 ? budget : 0)));

  export function reset() {
    revision++;
    records = [];
    counts = null;
    feedback = status = '';
    busy = running = resume = stopped = false;
  }

  async function check() {
    reset();
    const version = revision;
    busy = true;
    try {
      let session = await post('/api/search-console', { action: 'status' });
      if (session.connected && !session.properties?.length) session = await post('/api/search-console', { action: 'properties' });
      if (version !== revision) return;
      sites = session.properties ?? [];
      site = sites[0] ?? '';
      feedback = sites.length ? '' : session.connected
        ? t('No verified properties available for this account.')
        : t('Connect to Google and select a verified property, or choose another option.');
    } catch (error) { if (version === revision) feedback = error.message; }
    finally { if (version === revision) busy = false; }
  }

  async function preview() {
    if (!site || busy) return;
    reset();
    const version = revision;
    busy = true;
    feedback = t('Loading…');
    try {
      const { rows, total } = await selectionRows(base + '/crawl', selection, 100);
      if (version !== revision) return;
      const urls = [...new Set(rows.map(row => row.url))];
      const data = await post(base + '/search-console', { action: 'inspectionPreview', property: site, urls });
      if (version !== revision) return;
      records = urls.map(url => {
        const values = data.pages[url];
        return { url, values, state: values ? 'Retained' : values === null ? 'Pending' : 'Excluded' };
      });
      counts = { selected: rows.length, total, excluded: data.excluded.length };
    } catch (error) { if (version === revision) feedback = error.message; }
    finally { if (version === revision) busy = false; }
  }

  function save() {
    download('url-inspection.json', JSON.stringify({ property: site,
      results: records.map(row => Object.fromEntries(cells(row).map((value, i) => [headers[i], value]))) }, null, 2));
  }

  async function run() {
    if (busy || !input.reportValidity() || !next.size) return;
    const version = revision;
    const limit = next.size;
    stopped = false;
    busy = running = true;
    let message = '';
    for (let i = 0; i < limit; i++) {
      if (version !== revision || !input?.isConnected || stopped) break;
      const row = pending[0];
      status = t('Request {current} of {total}', { current: i + 1, total: limit });
      try {
        const result = await post(base + '/search-console', { action: 'inspect', property: site, url: row.url, pendingOnly: true });
        row.values = result.values;
        row.state = result.retained ? 'Retained' : result.unavailable ? 'Unavailable' : 'Fresh';
      } catch (error) {
        if ([401, 409, 429].includes(error.status)) {
          message = error.message;
          break;
        }
        row.state = error.status === 403 ? 'Denied' : error.status === 422 ? 'Unavailable' : 'Failed';
      }
      if (version !== revision || stopped || i + 1 === limit) break;
      await new Promise(resolve => setTimeout(resolve, 200));
    }
    if (version !== revision) return;
    running = busy = false;
    resume = true;
    status = [message, t('{count} pending', { count: pending.length })].filter(Boolean).join(' · ');
  }
</script>

<p>{t('Preview the first 100 filtered URLs locally. Only pending URLs are sent to Google when you start. Results are index snapshots, not live tests.')}</p>
<div class="row">
  <button type="button" disabled={busy} onclick={check}>{t('Load verified properties')}</button>
  {#if sites && !sites.length}<a href="/settings">{t('Connect Google Search Console')}</a>{/if}
</div>
{#if sites?.length}
  <div class="row">
    <label class="field">{t('Search Console property')}
      <select required disabled={busy} bind:value={site} onchange={reset}>
        {#each sites as value}<option {value}>{value}</option>{/each}
      </select>
    </label>
    <button type="button" disabled={busy} onclick={preview}>{t('Preview inspections')}</button>
  </div>
{/if}
<p role="status">{counts ? t('{selected} of {total} rows · {excluded} excluded · {count} new requests', { ...counts, count: pending.length }) : feedback}</p>
{#if counts}
  <div class="stack">
    <bdi>{site}</bdi>
    <p>{t('Check Google’s recorded index status. Google receives the full URL, including query parameters.')}</p>
    <label class="field">{t('Request limit per run')}
      <input type="number" min="1" max="100" required bind:this={input} bind:value={budget} disabled={busy}/>
    </label>
    <div class="row">
      <span role="status">{t('Requests this run: {count}', { count: next.size })}</span>
      <button type="button" disabled={busy || !next.size} onclick={run}>{t(resume ? 'Resume inspections' : 'Send to Google')}</button>
      {#if running}
        <button type="button" disabled={stopped} onclick={() => { stopped = true; status = t('Stopping after the current request…'); }}>{t('Cancel')}</button>
      {/if}
      <button type="button" onclick={save}>{t('Download results')}</button>
    </div>
    <p role="status">{status}</p>
    <div class="inspection-preview">
      <DataTable columns={headers.map(h => t(h))} label={t('URL inspection')}>
        {#each records as row}
          <tr>
            {#each cells(row) as cell, i}
              <td>
                {#if i !== 1}<bdi>{cell || '—'}</bdi>
                {:else if next.has(row)}<strong>{t('Next request')}</strong>
                {:else}{t(cell)}{/if}
              </td>
            {/each}
          </tr>
        {/each}
      </DataTable>
    </div>
  </div>
{/if}
