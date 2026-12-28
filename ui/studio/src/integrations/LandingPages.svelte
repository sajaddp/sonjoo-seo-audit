<script>
  import { tick } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { startAudit } from '../Confirm.svelte';
  import { api } from '../../../workbench/core.js';
  import { landingCandidates } from '../../../workbench/enrichment.js';
  import { t } from '../../../workbench/locale.js';
  import DataTable from './DataTable.svelte';

  let { base, result, audit, id } = $props();
  const url = $derived(result.url ?? audit?.startUrl);
  const scope = $derived({ url, sourceAuditId: id, crawl: true, staging: false });
  const selected = new SvelteMap();
  let grid = $state(), budget = $state();
  let busy = $state(false);
  let rows = $state.raw([]);
  let offset = $state(0);
  let status = $state('');
  let notes = $state([]);
  const batch = $derived(rows.slice(offset, offset + 25));
  const disabled = $derived(busy || selected.size === 0 || selected.size > 1000);

  async function load() {
    busy = true;
    selected.clear();
    offset = 0;
    rows = [];
    notes = [];
    status = t('Loading…');
    try {
      let performance, ga;
      try {
        performance = (await api(base + '/search-console'))?.performance;
      } catch (error) { notes.push('Search Console: ' + error.message); }
      try {
        ga = JSON.parse(localStorage.getItem('sonjoo.ga4.' + base + '/crawl'));
        if (ga && !Array.isArray(ga.data?.rows)) throw Error(t('No snapshot saved.'));
      } catch (error) { ga = null; notes.push('GA4: ' + error.message); }
      const { candidates, excluded } = await landingCandidates(scope, performance?.rows, ga?.data?.rows);
      rows = [...candidates].sort((a, b) => Number(b[1].match === 'unmatched') - Number(a[1].match === 'unmatched'));
      status = t('Unique URLs: {count} · Excluded: {excluded}', { count: rows.length, excluded });
      if (!rows.length) return;
      if (performance) notes.push(performance.source);
      if (ga) notes.push('GA4 · ' + ga.property + ' · ' + ga.start + ' – ' + ga.end);
    } catch (error) { status = error.message; }
    finally { busy = false; }
  }

  async function navigate(step) {
    offset += step;
    await tick();
    grid.focus();
  }

  async function start(event) {
    event.preventDefault();
    if (disabled) return;
    busy = true;
    try {
      const run = await startAudit(JSON.stringify({ ...scope, save: true, maxPages: budget.valueAsNumber, landingPages: Object.fromEntries(selected) }));
      if (run) location.assign('/activity?' + new URLSearchParams({ run: run.runId, open: 'report' }));
    } catch (error) { status = error.message; }
    finally { busy = false; }
  }
</script>

<p>{t('Use Search Console data from this audit or save a GA4 snapshot above. Preview only reads local data.')}</p>
<bdi>{url}</bdi>
<p>{t('Uses this audit’s filters. For a different origin, audit its final URL first. Robots rules are checked during the crawl.')}</p>
<div class="row">
  <button type="button" disabled={busy} onclick={load}>{t('Preview landing pages')}</button>
  <p role="status">{status}</p>
</div>
<div class="stack">
  {#each notes as note}<p>{note}</p>{/each}
  {#if rows.length}
    <p>{t('Choose up to 1,000 URLs. The new saved crawl shares one page budget across links, sitemaps and selected URLs.')}</p>
    <form class="stack" onsubmit={start}>
      <div class="stack">
        <DataTable bind:this={grid} label={t('Landing pages')} style="landing-preview" columns={[t('Select'), t('URL'), t('Source'), t('Search Console match')]}>
          {#each batch as [address, { sources, match }]}
            <tr>
              <td><input type="checkbox" checked={selected.has(address)} aria-label={address}
                onchange={event => event.currentTarget.checked ? selected.set(address, [...sources]) : selected.delete(address)}/></td>
              <td><bdi>{address}</bdi></td><td>{[...sources].map(s => s === 'gsc' ? 'Search Console' : 'GA4').join(', ')}</td>
              <td>{match ? t(match === 'matched' ? 'Matched' : 'Unmatched') : '—'}</td>
            </tr>
          {/each}
        </DataTable>
        <div class="row">
          <button type="button" onclick={() => { for (const [url, { sources }] of batch) selected.set(url, [...sources]); }}>{t('Select this page')}</button>
          {#if offset > 0}<button type="button" onclick={() => navigate(-25)}>{t('Previous')}</button>{/if}
          {#if offset + batch.length < rows.length}<button type="button" onclick={() => navigate(25)}>{t('Next')}</button>{/if}
        </div>
      </div>
      <div class="row">
        <label class="field">{t('Page budget')}<input type="number" min="1" required value={result.run?.maxPages ?? 50} bind:this={budget}/></label>
        <span role="status">{t('{count} selected', { count: selected.size })}</span>
        <button type="submit" class="primary" {disabled}>{t('Start linked crawl')}</button>
      </div>
    </form>
  {/if}
</div>
