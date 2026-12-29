<script>
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { ctrAnalysis, queryRows } from '../../../workbench/search-insights.js';
  import { download } from '../../../workbench/tools.js';
  import Results from './Results.svelte';
  import DataTable from './DataTable.svelte';

  let { performance, rows, page, metrics } = $props();
  let device = $state('all');
  let brand = $state('');
  let filter = $state('');
  let segment = $state('all');
  let band = $state('');
  let details = $state();
  const devices = $derived(performance.queries.devices ?? {});
  const terms = $derived(brand.toLowerCase().split(/[,،]/).map(s => s.trim()).filter(Boolean));
  const search = $derived(filter.trim().toLowerCase());
  const samples = $derived(device === 'all' ? rows : queryRows(devices[device]));
  const analysis = $derived(ctrAnalysis(samples, terms, terms.length ? segment : 'all', search));
  const bands = $derived(analysis.bands);
  const selected = $derived(analysis.details.filter(row => !band || row.band === band));
  const maxClicks = $derived(Math.max(1, ...bands.map(g => g.clicks)));
  const limited = $derived(device === 'all' ? performance.queries.truncated : performance.queries.devicesTruncated);
  const percent = value => value == null ? '—' : (100 * value).toFixed(2) + '%';
  const gap = value => value == null ? t('Insufficient data') : value.toFixed(2) + ' pp';
  function save() {
    download('ctr.json', JSON.stringify({
      source: performance.source, truncated: limited, device, terms, segment,
      brandMatch: 'case-insensitive substring', gapUnit: 'percentage points', search, band,
      bands: bands.filter(g => !band || g.band === band), rows: selected,
    }));
  }
</script>

{#snippet bar(value, max)}
  <td>{#if value == null}—{:else}<div>{max == null ? percent(value) : value}<meter min="0" max={max ?? 1} {value} aria-hidden="true"></meter></div>{/if}</td>
{/snippet}

<div class="stack">
  <p class="muted">{t('Brand terms match any comma-separated substring, ignoring case. Leave blank for all queries.')}</p>
  <div class="row" oninput={() => { band = ''; if (!terms.length) segment = 'all'; }}>
    <label class="field">{t('Device')}<select bind:value={device} disabled={!Object.keys(devices).length}>
      <option value="all">{t('All devices')}</option>
      {#each Object.keys(devices) as name}<option value={name}>{t(name || 'Unknown')}</option>{/each}
    </select></label>
    <label class="field">{t('Brand terms')}<input type="text" maxlength="300" placeholder="Sonjoo, Sonjoo SEO" bind:value={brand}/></label>
    <label class="field">{t('Segment')}<select bind:value={segment} disabled={!terms.length}>
      <option value="all">{t('All queries')}</option><option value="brand">{t('Branded')}</option><option value="other">{t('Non-branded')}</option>
    </select></label>
    <label class="field">{t('Filter by query or URL')}<input type="search" maxlength="300" bind:value={filter}/></label>
  </div>
  {#if !Object.keys(devices).length}<p class="muted">{t('Device data unavailable.')}</p>{/if}
  <p class="muted">{t('Site CTR uses total clicks divided by impressions in the same position band, device and segment. Search and drill-down keep that baseline. Each detail excludes its own row.')}</p>
  <p class="muted">{t('A gap needs 10 impressions and at least 3 peer rows with 100 combined impressions. Negative values mean fewer clicks than expected.')}</p>
  <div class="stack">
    {#if limited}<p class="muted">{t('Results may be truncated at 20,000 rows.')}</p>{/if}
    {#if bands.length}
      <DataTable label={t('CTR by position')} columns={['Position', 'Samples', 'Impressions', 'Clicks', 'CTR', 'Site CTR', 'Gap (pp)', 'Peers', 'Peer impressions'].map(name => t(name))}>
        {#each bands as g}
          <tr>
            <td><button type="button" class="button" onclick={async () => { band = g.band; await tick(); details.focus(); }}>{t(g.band)}</button></td>
            <td>{g.samples}</td><td>{g.impressions}</td>
            {@render bar(g.clicks, maxClicks)}{@render bar(g.ctr, null)}{@render bar(g.baseline, null)}
            <td>{gap(g.gap)}</td><td>{g.peers}</td><td>{g.peerImpressions}</td>
          </tr>
        {/each}
      </DataTable>
    {:else}<p class="muted">{t('No matching results.')}</p>{/if}
  </div>
  <div class="stack" tabindex="-1" bind:this={details}>
    <div class="row">
      {#if band}<button class="button" type="button" onclick={() => band = ''}>{t('All positions')}</button>{t(band)}{/if}
      <button class="button" type="button" onclick={save}>{t('Export selection')}</button>
    </div>
    <Results label="CTR by query" columns={['Query', 'Page', 'Impressions', 'Clicks', 'CTR', 'Avg. position', 'Site CTR', 'Gap (pp)', 'Peers', 'Peer impressions']} rows={selected}>
      {#snippet children(row)}
        <td><bdi>{row.query}</bdi></td><td>{@render page(row.url)}</td>{@render metrics(row)}
        <td>{percent(row.baseline)}</td><td>{gap(row.gap)}</td><td>{row.peers}</td><td>{row.peerImpressions}</td>
      {/snippet}
    </Results>
  </div>
</div>
